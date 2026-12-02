//! A person's menu in a call (`docs/design.md` §17.6), beside their row on the call card: their
//! name and 24 pt avatar, their volume for you (0 to 200 %, full in the middle), Mute for me
//! (which sets the volume aside without moving it), then View profile and Message. Both apply to
//! their microphone on this device only and are remembered by their ID across calls. Spotlight
//! comes with video (slice B); the moderators' items only once the backend has them.
//!
//! Owns the menu's body and its slider; the volume's rule and keeping it are `call`'s and
//! `call_volumes`', a press the shell's (`shell/call_pill.rs`).

use papo_sdk::{AccountId, PlaybackSettings, Uuid};
use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::avatar_photos::AvatarPhotos;
use crate::design::settings::{KNOB, KNOB_SHADOW};
use crate::design::{
    AVATAR_CARD_PERSON, FOCUS_RING_PT, Look, ROW_ICON_PT, SPACE_LG, SPACE_MD, SPACE_SM,
    TYPE_BODY_STRONG, TYPE_CODE, VOLUME_MAX_PERCENT, VOLUME_STEP_PERCENT, VOLUME_THUMB_PT,
    VOLUME_TRACK_PT,
};
use crate::icons::{CHAT, MIC, MIC_OFF, SPEAKER, USER};
use crate::menu::{CallPersonAction, Entry, MenuAction, MenuItem, PersonAction};
use crate::person_avatar::person_avatar;
use crate::shell::Shell;
use crate::strings;
use crate::timeline::TimelineKey;

/// Whose menu it is: a person in the call `account` is in, on `channel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CallPerson {
    pub(crate) account: AccountId,
    pub(crate) channel: Uuid,
    pub(crate) user: Uuid,
    /// Opened from their screen's tile: it closes when the share stops, as its anchor goes.
    pub(crate) from_screen: bool,
}

/// The element key of the volume slider.
pub(crate) const VOLUME_KEY: &str = "call-person-volume";
/// The element key of Mute for me.
pub(crate) const MUTE_KEY: &str = "call-person-mute";

/// The menu's body for `person`, named `name`, at `volume`.
pub(crate) fn body(
    person: CallPerson,
    name: &str,
    volume: PlaybackSettings,
    photos: &AvatarPhotos,
    look: &Look,
) -> El {
    let head = row()
        .w_full()
        .px(look.space(SPACE_LG))
        .py(look.space(SPACE_MD))
        .gap(look.space(SPACE_MD))
        .center_y()
        .child(
            el().size(AVATAR_CARD_PERSON.side_pt, AVATAR_CARD_PERSON.side_pt)
                .child(person_avatar(
                    name,
                    photos.user(person.account, person.user),
                    AVATAR_CARD_PERSON,
                    None,
                    look.palette.surface_pill,
                    look,
                )),
        )
        .child(
            text(name)
                .font(look.font(TYPE_BODY_STRONG))
                .color(look.palette.text_primary)
                .max_lines(1)
                .min_w(0.0)
                .shrink(),
        );
    let key = TimelineKey {
        account: person.account,
        channel: person.channel,
    };
    let user = person.user;
    let items = [
        Entry::Item(
            MenuItem::plain(
                MUTE_KEY,
                strings::call_mute_for_me(!volume.muted),
                MenuAction::CallPerson {
                    user,
                    action: CallPersonAction::MuteForMe,
                },
                false,
            )
            .with_icon(if volume.muted { &MIC } else { &MIC_OFF }),
        ),
        Entry::Divider,
        Entry::Item(
            MenuItem::plain(
                "call-person-profile",
                strings::menu_view_profile(),
                MenuAction::CallPerson {
                    user,
                    action: CallPersonAction::ViewProfile,
                },
                false,
            )
            .with_icon(&USER),
        ),
        Entry::Item(
            MenuItem::plain(
                "call-person-message",
                strings::card_message(),
                MenuAction::Person {
                    key,
                    user,
                    action: PersonAction::Message,
                },
                false,
            )
            .with_icon(&CHAT),
        ),
    ];
    col()
        .w_full()
        .child(head)
        .child(volume_row(user, name, volume, look))
        .children(items.iter().enumerate().map(|(index, entry)| match entry {
            Entry::Item(item) => crate::menu::item_row(item, index == 0, look),
            _ => crate::menu::divider_line(look),
        }))
}

/// The volume: `speaker`, the slider and its value. A drag is heard as it goes and kept when
/// it lets go; the arrows step it 5 %, Home and End go to the ends.
fn volume_row(user: Uuid, name: &str, volume: PlaybackSettings, look: &Look) -> El {
    let percent = volume.gain_percent;
    let share = f32::from(percent) / f32::from(VOLUME_MAX_PERCENT);
    let value = strings::call_volume_value(percent);
    let thumb = el()
        .size(VOLUME_THUMB_PT, VOLUME_THUMB_PT)
        .radius(VOLUME_THUMB_PT / 2.0)
        .fill(KNOB)
        .shadow(1.0, 4.0, KNOB_SHADOW);
    // The thumb rides between two spacers sharing what is left of the track.
    let rail = row()
        .w_full()
        .h(VOLUME_THUMB_PT)
        .center_y()
        .child(el().grow(share.max(1e-4)))
        .child(thumb)
        .child(el().grow((1.0 - share).max(1e-4)));
    let track = el()
        .w_full()
        .h(VOLUME_TRACK_PT)
        .radius(VOLUME_TRACK_PT / 2.0)
        .fill(look.palette.line_strong)
        .child(
            el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w_frac(share.clamp(0.0, 1.0))
                .radius(VOLUME_TRACK_PT / 2.0)
                .fill(look.palette.accent),
        );
    let slider = el()
        .key(VOLUME_KEY)
        .grow(1.0)
        .min_w(0.0)
        .h(VOLUME_THUMB_PT)
        .center_y()
        .role("slider")
        .label(strings::call_volume(name))
        .range_value(f64::from(percent), 0.0, f64::from(VOLUME_MAX_PERCENT))
        .range_step(f64::from(VOLUME_STEP_PERCENT))
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_drag(move |shell: &mut Shell, drag, tx| {
            if drag.phase == rune::Phase::Up && drag.cancelled() {
                // What was heard during the drag stays, and is kept.
                shell.call_volume_kept(user, tx);
                return;
            }
            let travel = (drag.w - VOLUME_THUMB_PT).max(1.0);
            let at = ((drag.x - VOLUME_THUMB_PT / 2.0) / travel).clamp(0.0, 1.0);
            let done = drag.phase == rune::Phase::Up;
            shell.call_volume_set(user, stepped(at), done, tx);
        })
        .on_key(move |shell: &mut Shell, key: &KeyEvent, tx: &mut Tx| {
            let Some(to) = key_percent(key, percent) else {
                return false;
            };
            shell.call_volume_set(user, to, true, tx);
            true
        })
        .child(
            el().w_full()
                .child(track)
                .child(rail.absolute(0.0, -(VOLUME_THUMB_PT - VOLUME_TRACK_PT) / 2.0)),
        );
    row()
        .w_full()
        .px(look.space(SPACE_LG))
        .pb(look.space(SPACE_SM))
        .gap(look.space(SPACE_MD))
        .center_y()
        .child(
            icon(&SPEAKER, ROW_ICON_PT)
                .color(look.palette.text_secondary)
                .a11y_hidden(),
        )
        .child(slider)
        .child(
            text(value)
                .font(look.font(TYPE_CODE))
                .color(look.palette.text_secondary)
                .a11y_hidden(),
        )
}

/// The volume at `at` of the track, on the 5 % steps.
fn stepped(at: f32) -> u16 {
    let step = f32::from(VOLUME_STEP_PERCENT);
    let steps = (at * f32::from(VOLUME_MAX_PERCENT) / step).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0 to 40 steps"
    )]
    let steps = steps.clamp(0.0, 40.0) as u16;
    steps * VOLUME_STEP_PERCENT
}

/// Where a key moves a volume at `percent`.
fn key_percent(key: &KeyEvent, percent: u16) -> Option<u16> {
    let next = match key.key {
        Key::Left | Key::Down => percent.saturating_sub(VOLUME_STEP_PERCENT),
        Key::Right | Key::Up => percent.saturating_add(VOLUME_STEP_PERCENT),
        Key::Home => 0,
        Key::End => VOLUME_MAX_PERCENT,
        _ => return None,
    };
    Some(next.min(VOLUME_MAX_PERCENT))
}

#[cfg(test)]
mod tests {
    use super::stepped;

    #[test]
    fn the_track_reads_in_five_percent_steps_from_0_to_200() {
        assert_eq!(stepped(0.0), 0);
        assert_eq!(stepped(0.5), 100);
        assert_eq!(stepped(0.51), 100);
        assert_eq!(stepped(0.52), 105);
        assert_eq!(stepped(1.0), 200);
        assert_eq!(stepped(1.7), 200);
    }
}
