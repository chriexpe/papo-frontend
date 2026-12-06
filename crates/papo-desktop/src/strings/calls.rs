//! Calls' strings (`docs/design.md` §17.11, §17.10): the stage, its controls, the people in a
//! call channel, and what assistive technology hears of them.

use super::{I18N, Key, PluralKey, catalog};
use crate::call::shown::PersonAudio;
use crate::call::{Retry, Setback};

/// Join, on the stage.
pub(crate) fn call_join() -> &'static str {
    text!("call.join")
}

/// The stage's microphone before Join, named for what pressing it chooses.
pub(crate) fn call_join_mic(now_on: bool) -> &'static str {
    if now_on {
        text!("call.join_mic_off")
    } else {
        text!("call.join_mic_on")
    }
}

/// Leave.
pub(crate) fn call_leave() -> &'static str {
    text!("call.leave")
}

/// The empty stage's line.
pub(crate) fn call_nobody() -> &'static str {
    text!("call.nobody")
}

/// The empty stage's sub-line.
pub(crate) fn call_nobody_sub() -> &'static str {
    text!("call.nobody.sub")
}

/// "{n} in the call".
pub(crate) fn call_count(people: usize) -> String {
    template!("call.count", "n" => people.to_string())
}

/// "Connecting…", beside the ring.
pub(crate) fn call_connecting() -> &'static str {
    text!("call.connecting")
}

/// Joining failed on the way.
pub(crate) fn call_failed() -> &'static str {
    text!("call.failed")
}

/// Without Connect to voice.
pub(crate) fn call_cant_join() -> &'static str {
    text!("call.cant_join")
}

/// A capped call at its cap.
pub(crate) fn call_full() -> &'static str {
    text!("call.full")
}

/// The microphone control, named for what pressing it does.
pub(crate) fn call_mic(now_on: bool) -> &'static str {
    if now_on {
        text!("call.mic_off")
    } else {
        text!("call.mic_on")
    }
}

/// The sound control, named for what pressing it does.
pub(crate) fn call_sound(now_on: bool) -> &'static str {
    if now_on {
        text!("call.sound_off")
    } else {
        text!("call.sound_on")
    }
}

/// You, under your avatar on the stage.
pub(crate) fn call_you() -> &'static str {
    text!("call.you")
}

/// The row after a call channel's first people: "{n} more".
pub(crate) fn call_more(people: usize) -> String {
    template!("call.more", "n" => people.to_string())
}

/// The strip's or the avatar row's last place, "+n", as it is spoken: "{n} more, opens the
/// people list" (§17.12).
pub(crate) fn call_more_people(people: usize) -> String {
    template!("call.more_people", "n" => people.to_string())
}

/// The avatar row under a call's tiles, as a group (§17.12): "Others in the call, {n}".
pub(crate) fn call_others(people: usize) -> String {
    template!("call.others", "n" => people.to_string())
}

/// Under the room of avatars' "+n": "Everyone".
pub(crate) fn call_everyone() -> &'static str {
    text!("call.everyone")
}

/// The people list (§17.12), as a menu.
pub(crate) fn call_people() -> &'static str {
    text!("call.people")
}

/// The stage, as a region: "Call in {channel}, {n} people".
pub(crate) fn call_stage_label(channel: &str, people: usize) -> String {
    const KEY: PluralKey = PluralKey::named(catalog::PLURALS, "call.stage_label");
    let count = u64::try_from(people).unwrap_or(u64::MAX);
    I18N.plural_format(KEY, count, &[("channel", &channel)])
}

/// A person on the stage or under a call channel, with what is so of them: their sound off,
/// their microphone off, or talking (never said moment to moment, only as part of their name).
pub(crate) fn call_person(name: &str, talking: bool, audio: PersonAudio) -> String {
    match audio {
        PersonAudio::SoundOff => template!("call.person_sound_off", "name" => name),
        PersonAudio::MicOff => template!("call.person_mic_off", "name" => name),
        PersonAudio::Heard if talking => template!("call.person_talking", "name" => name),
        PersonAudio::Heard => name.to_owned(),
    }
}

/// A call channel's row with people in it: "{channel}, {n} in the call".
pub(crate) fn call_channel_label(channel: &str, people: usize) -> String {
    template!("call.channel_label", "channel" => channel, "n" => people.to_string())
}

/// The rail tile of the server you are in a call on.
pub(crate) fn call_rail_in_call(server: &str) -> String {
    template!("call.rail_in_call", "server" => server)
}

/// What a call that didn't hold says, on its stage and on the call pill.
pub(crate) fn call_setback(setback: Setback) -> &'static str {
    match setback {
        Setback::CantJoin => call_cant_join(),
        Setback::Full => call_full(),
        Setback::Failed => call_failed(),
        Setback::Lost => text!("call.lost"),
        Setback::Removed => text!("call.removed"),
        Setback::AccessChanged => text!("call.access_changed"),
        Setback::Closed => text!("call.closed"),
        Setback::Unexpected => text!("call.unexpected"),
    }
}

/// A call whose channel is no longer listed: "Call".
pub(crate) fn call_unnamed() -> &'static str {
    text!("call.unnamed")
}

/// "Reconnecting…", on the call pill.
pub(crate) fn call_reconnecting() -> &'static str {
    text!("call.reconnecting")
}

/// "Weak connection", on the call pill.
pub(crate) fn call_weak() -> &'static str {
    text!("call.weak")
}

/// The pill's retry after an ending: Try again, or Rejoin.
pub(crate) fn call_retry(retry: Retry) -> &'static str {
    match retry {
        Retry::TryAgain => text!("call.try_again"),
        Retry::Rejoin => text!("call.rejoin"),
    }
}

/// "You left {channel}".
pub(crate) fn call_left(channel: &str) -> String {
    template!("call.left", "channel" => channel)
}

/// The call pill, as a group: "Call in {channel} on {server}", with who talks first.
pub(crate) fn call_pill_label(channel: &str, server: &str, talking: Option<&str>) -> String {
    if let Some(name) = talking {
        template!(
            "call.pill_label_talking",
            "channel" => channel,
            "server" => server,
            "name" => name
        )
    } else {
        template!("call.pill_label", "channel" => channel, "server" => server)
    }
}

/// The pill's body, which opens the card.
pub(crate) fn call_details() -> &'static str {
    text!("call.details")
}

/// The card's first line: "{server} · {ms} ms".
pub(crate) fn call_server_trip(server: &str, round_trip_ms: u32) -> String {
    template!("call.server_trip", "server" => server, "ms" => round_trip_ms.to_string())
}

/// The card's way back to the call's channel: "Go to {channel}".
pub(crate) fn call_go_to(channel: &str) -> String {
    template!("call.go_to", "channel" => channel)
}

/// A person's volume slider, spoken: "Volume for {name}".
pub(crate) fn call_volume(name: &str) -> String {
    template!("call.volume", "name" => name)
}

/// A person's share's sound slider, spoken: "Volume for {name}'s screen".
pub(crate) fn call_screen_volume(name: &str) -> String {
    template!("call.screen_volume", "name" => name)
}

/// A person's menu's voice group, while their share's sound has its own: "Voice".
pub(crate) fn call_person_voice() -> &'static str {
    text!("call.person_voice")
}

/// A person's menu's group for their share's sound: "Screen sound".
pub(crate) fn call_person_screen_sound() -> &'static str {
    text!("call.person_screen_sound")
}

/// A volume's value: "{n} %".
pub(crate) fn call_volume_value(percent: u16) -> String {
    template!("call.volume_value", "n" => percent.to_string())
}

/// Mute for me (or, once muted, Unmute for me), in a person's menu: named for what a press
/// does.
pub(crate) fn call_mute_for_me(heard: bool) -> &'static str {
    if heard {
        text!("call.mute_for_me")
    } else {
        text!("call.unmute_for_me")
    }
}
