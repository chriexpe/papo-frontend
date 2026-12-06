//! The call card (`docs/design.md` §17.3): the call pill grown. Where the header leaves it
//! room, the floating pill stretches to 300 pt and grows down with its row kept on top; once
//! the pill has shed parts, the card hangs one gap under it instead, its left edge on the
//! pill's (moved left only as far as it must to stay 8 pt from the edge), its first row
//! holding what the pill shed. The pill above the account grows it upward, as wide, its two
//! rows kept at the foot. In it: the server and the round trip (or the problem; the pill above
//! the account says these itself), the people (their talking
//! rings and marks; a press opens their menu), then Turn off sound and the way back to the
//! call's channel. The device rows and Share screen come with their slices; nothing is in both
//! the pill and the card. Escape or a press outside folds it.
//!
//! Owns the card's look and where it sits; what it shows is `call::pill`'s, its presses the
//! shell's (`shell/call_pill.rs`), a person's menu `call_card::person_menu`'s.

pub(crate) mod person_menu;

use papo_sdk::{AudioDeviceKind, Uuid};
use rune::{El, ScrollSpec, col, el, icon, row, text};

use crate::account_switch::{choice, divider, section};
use crate::avatar_photos::AvatarPhotos;
use crate::call::pill::{CallCard, PillCall, Problem};
use crate::call::shown::Person;
use crate::call_pill::{Parts, PillRoom, Shed, call_row, name_slot, pad_pt};
use crate::design::{
    ACCOUNT_CALL_HEIGHT_PT, AVATAR_CARD_PERSON, CALL_CARD_EDGE_PT, CALL_CARD_WIDTH_PT,
    CARD_PEOPLE_MAX_PT, CARD_PERSON_ROW_PT, HEADER_PILL_HEIGHT, Look, PARTICIPANT_MARK_PT,
    PARTICIPANT_RING_PT, PILL_CALL_GAP_PT, RADIUS_PILL, ROW_ICON_PT, SPACE_MD, SPACE_SM, Surfaces,
    TYPE_BODY, TYPE_CAPTION,
};
use crate::icons::{
    CAMERA, CHEVRON_RIGHT, HEADPHONES, HEADPHONES_OFF, JUMP, MIC, MIC_OFF, SCREEN_SHARE,
};
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;
use crate::strings;

/// The element key of the card.
pub(crate) const CALL_CARD_KEY: &str = "call-card";
/// The prefix of the card's first row's keys.
pub(crate) const CARD_PREFIX: &str = "call-card";
/// The element key of Share screen (Stop sharing while you share).
pub(crate) const CARD_SHARE_KEY: &str = "call-card-share";
/// The element key of Turn off sound.
pub(crate) const CARD_SOUND_KEY: &str = "call-card-sound";
/// The element key of the way back to the call's channel.
pub(crate) const CARD_GO_KEY: &str = "call-card-go";
/// The element keys of Microphone ›, Speaker › and Camera ›.
pub(crate) const CARD_MIC_KEY: &str = "call-card-microphone";
pub(crate) const CARD_SPEAKER_KEY: &str = "call-card-speaker";
pub(crate) const CARD_CAMERA_KEY: &str = "call-card-camera";

/// The element key of person `user`'s row on the card.
pub(crate) fn card_person_key(user: Uuid) -> String {
    format!("call-card-person-{user}")
}

/// Where the card grows from.
pub(crate) enum CardPlace {
    /// The floating pill in the header, as much as it has shed, in the room the header leaves.
    Header { shed: Shed, room: PillRoom },
    /// The pill above the account, at `pill` in window points, in a window `window_h` tall: the
    /// card grows upward over it, the pill's two `rows` kept at its foot.
    Account {
        pill: [f32; 4],
        window_h: f32,
        rows: Box<[El; 2]>,
    },
}

/// What the card draws, and with what.
pub(crate) struct ShownCard<'a> {
    pub(crate) call: &'a PillCall,
    pub(crate) card: &'a CallCard,
    /// The call's channel and server, by name.
    pub(crate) channel: &'a str,
    pub(crate) server: &'a str,
    pub(crate) place: CardPlace,
    pub(crate) photos: &'a AvatarPhotos,
    /// The microphone and the speaker chosen for calls, by name ("System default").
    pub(crate) microphone: &'a str,
    pub(crate) speaker: &'a str,
    /// The camera chosen, or "System default".
    pub(crate) camera: &'a str,
}

/// The card, over everything; none until its pill has been laid out.
pub(crate) fn view(shown: ShownCard<'_>, look: &Look) -> Option<El> {
    let card = col()
        .key(CALL_CARD_KEY)
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("dialog")
        .label(strings::call_details())
        .modal(true, Shell::close_call_card)
        .hearing_call_keys();
    let body = [people(&shown, look), divider(look), actions(&shown, look)];
    match shown.place {
        CardPlace::Header { shed, ref room } => {
            let [pill_x, pill_y, pill_w, pill_h] = room.pill?;
            let stretched = shed == Shed::Nothing
                && room
                    .available_pt(look)
                    .is_some_and(|available| available >= CALL_CARD_WIDTH_PT);
            let (x, y, width, first) = if stretched {
                let width = CALL_CARD_WIDTH_PT.max(pill_w);
                (pill_x, pill_y, width, Some(Parts::ALL))
            } else {
                let right = room
                    .header
                    .map_or(f32::INFINITY, |[left, _, width, _]| left + width);
                let x = pill_x
                    .min(right - CALL_CARD_EDGE_PT - CALL_CARD_WIDTH_PT)
                    .max(CALL_CARD_EDGE_PT);
                let rest = shed.parts().rest();
                let shed_any = rest.talkers || rest.name || rest.controls;
                (
                    x,
                    pill_y + pill_h + look.space(SPACE_SM),
                    CALL_CARD_WIDTH_PT,
                    shed_any.then_some(rest),
                )
            };
            let mut card = card.pin(Some(x), Some(y), None, None).w(width);
            if let Some(parts) = first {
                card = card
                    .child(first_row(&shown, parts, look))
                    .child(divider(look));
            }
            Some(card.children(body))
        }
        CardPlace::Account {
            pill: [x, y, width, height],
            window_h,
            rows,
        } => {
            let foot = col()
                .w_full()
                .h(ACCOUNT_CALL_HEIGHT_PT)
                .px(look.space(SPACE_MD))
                .justify_center()
                .children(*rows);
            Some(
                card.pin(Some(x), None, None, Some((window_h - y - height).max(0.0)))
                    .w(width)
                    .children(body)
                    .child(divider(look))
                    .child(foot),
            )
        }
    }
}

/// The pill's row: all of it over the stretched pill, or what the collapsed pill shed.
fn first_row(shown: &ShownCard<'_>, parts: Parts, look: &Look) -> El {
    let mut children = call_row(
        shown.call,
        parts,
        CARD_PREFIX,
        shown.channel,
        true,
        shown.photos,
        look,
    );
    // The body takes what the controls leave, so they sit at the card's end.
    children.insert(1, el().grow(1.0));
    row()
        .w_full()
        .h(look.space(HEADER_PILL_HEIGHT))
        .px(pad_pt(look))
        .gap(PILL_CALL_GAP_PT)
        .center_y()
        .children(children)
}

/// The server and the round trip, or the problem in its colour; then the people.
fn people(shown: &ShownCard<'_>, look: &Look) -> El {
    let (line, colour) = match shown.call.problem {
        Some(problem) => (
            name_slot(shown.call, shown.channel),
            match problem {
                Problem::Connecting => look.palette.text_muted,
                Problem::Reconnecting | Problem::Weak => look.palette.warning,
            },
        ),
        None => (
            shown.card.round_trip_ms.map_or_else(
                || shown.server.to_owned(),
                |round_trip_ms| strings::call_server_trip(shown.server, round_trip_ms),
            ),
            look.palette.text_muted,
        ),
    };
    let line = (!matches!(shown.place, CardPlace::Account { .. })).then(|| {
        el().w_full()
            .px(look.space(SPACE_MD))
            .pb(look.space(SPACE_SM))
            .child(
                text(line)
                    .font(look.font(TYPE_CAPTION))
                    .color(colour)
                    .max_lines(1)
                    .role("status"),
            )
    });
    // A crowded call scrolls inside the card rather than growing it past the window.
    let people = col()
        .w_full()
        .max_h(CARD_PEOPLE_MAX_PT)
        .on_hover_change(|shell: &mut Shell, on, _| shell.call_list_hovered(on))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .children(
            shown
                .card
                .people
                .iter()
                .map(|person| person_row(shown, person, look)),
        );
    section(look).children(line).child(people)
}

/// A person: their 24 pt avatar (ringed while they talk), their name and their marks. A press
/// opens their menu beside the row; yours has none.
fn person_row(shown: &ShownCard<'_>, person: &Person, look: &Look) -> El {
    let name = if person.you {
        strings::call_you()
    } else {
        person.name.as_deref().unwrap_or(strings::someone())
    };
    let photo_name = person.name.as_deref().unwrap_or(name);
    let mut avatar = el()
        .size(AVATAR_CARD_PERSON.side_pt, AVATAR_CARD_PERSON.side_pt)
        .radius(look.radius(AVATAR_CARD_PERSON.radius))
        .child(person_avatar(
            photo_name,
            shown.photos.user(shown.call.account, person.user),
            AVATAR_CARD_PERSON,
            None,
            look.palette.surface_pill,
            look,
        ));
    if person.talking {
        avatar = avatar.outline(
            PARTICIPANT_RING_PT,
            PARTICIPANT_RING_PT,
            look.palette.call_speaking,
        );
    }
    let marks = [
        (person.audio.mic_off(), &MIC_OFF),
        (person.audio.sound_off(), &HEADPHONES_OFF),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, mark)| {
        icon(mark, PARTICIPANT_MARK_PT)
            .color(look.palette.danger)
            .a11y_hidden()
    });
    let key = card_person_key(person.user);
    let mut row = choice(key.clone(), look)
        .min_h(CARD_PERSON_ROW_PT)
        .label(strings::call_person(name, person.talking, person.audio))
        .child(avatar)
        .child(
            text(name)
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary)
                .max_lines(1)
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(row().gap(look.space(SPACE_SM)).center_y().children(marks));
    if person.you {
        row = row.focusable(false).hover(rune::Color::TRANSPARENT);
    } else {
        let user = person.user;
        row = row
            .role("button")
            .on_press_tx(move |shell: &mut Shell, tx| {
                shell.call_card_person_pressed(user, key.clone(), tx);
            });
    }
    row
}

/// Share screen (Stop sharing), Turn off (on) sound, Microphone ›, Speaker › and Camera › with
/// their devices, and the way back to the call's channel.
fn actions(shown: &ShownCard<'_>, look: &Look) -> El {
    let sharing = crate::call::shown::you_share(&shown.card.people);
    let words = strings::call_share(sharing);
    let mark_colour = if sharing {
        look.palette.accent
    } else {
        look.palette.text_secondary
    };
    let share = choice(CARD_SHARE_KEY.to_owned(), look)
        .role("button")
        .label(words)
        .on_press(|shell: &mut Shell| shell.call_share_pressed())
        .child(icon(&SCREEN_SHARE, ROW_ICON_PT).color(mark_colour))
        .child(action_words(words, look));
    let sound_on = !shown.call.mic.audio.sound_off();
    // The icon says the sound as it is, the words what a press does.
    let (mark, words) = if sound_on {
        (&HEADPHONES, strings::call_sound(true))
    } else {
        (&HEADPHONES_OFF, strings::call_sound(false))
    };
    let sound = choice(CARD_SOUND_KEY.to_owned(), look)
        .role("button")
        .label(words)
        .on_press(|shell: &mut Shell| shell.call_sound_pressed())
        .child(icon(mark, ROW_ICON_PT).color(look.palette.text_secondary))
        .child(action_words(words, look));
    let words = strings::call_go_to(shown.channel);
    let go = choice(CARD_GO_KEY.to_owned(), look)
        .role("button")
        .label(words.as_str())
        .on_press_tx(|shell: &mut Shell, tx| shell.call_card_go_pressed(tx))
        .child(icon(&JUMP, ROW_ICON_PT).color(look.palette.text_secondary))
        .child(action_words(&words, look));
    section(look)
        .child(share)
        .child(sound)
        .child(device_row(
            CardDevice::Audio(AudioDeviceKind::Microphone),
            shown.microphone,
            look,
        ))
        .child(device_row(
            CardDevice::Audio(AudioDeviceKind::Speaker),
            shown.speaker,
            look,
        ))
        .child(device_row(CardDevice::Camera, shown.camera, look))
        .child(go)
}

/// A device row's kind.
#[derive(Clone, Copy)]
enum CardDevice {
    Audio(AudioDeviceKind),
    Camera,
}

/// Microphone ›, Speaker › or Camera ›, its device under it: the devices of its kind beside it.
fn device_row(kind: CardDevice, device: &str, look: &Look) -> El {
    let (key, mark, title) = match kind {
        CardDevice::Audio(AudioDeviceKind::Microphone) => {
            (CARD_MIC_KEY, &MIC, strings::settings_microphone())
        }
        CardDevice::Audio(AudioDeviceKind::Speaker) => {
            (CARD_SPEAKER_KEY, &HEADPHONES, strings::settings_speaker())
        }
        CardDevice::Camera => (CARD_CAMERA_KEY, &CAMERA, strings::settings_camera()),
    };
    choice(key.to_owned(), look)
        .role("button")
        .label(format!("{title}, {device}"))
        .on_press_tx(move |shell: &mut Shell, tx| match kind {
            CardDevice::Audio(kind) => shell.open_device_menu(kind, key.to_owned(), tx),
            CardDevice::Camera => shell.open_camera_menu(key.to_owned(), tx),
        })
        .child(icon(mark, ROW_ICON_PT).color(look.palette.text_secondary))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden()
                .child(
                    text(title)
                        .font(look.font(TYPE_BODY))
                        .color(look.palette.text_primary)
                        .max_lines(1),
                )
                .child(
                    text(device.to_owned())
                        .font(look.font(TYPE_CAPTION))
                        .color(look.palette.text_muted)
                        .max_lines(1),
                ),
        )
        .child(icon(&CHEVRON_RIGHT, ROW_ICON_PT).color(look.palette.text_muted))
}

fn action_words(words: &str, look: &Look) -> El {
    text(words)
        .font(look.font(TYPE_BODY))
        .color(look.palette.text_primary)
        .max_lines(1)
        .grow(1.0)
        .min_w(0.0)
        .a11y_hidden()
}
