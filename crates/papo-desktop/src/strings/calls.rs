//! Calls' strings (`docs/design.md` §17.11, §17.10): the stage, its controls, the people in a
//! call channel, and what assistive technology hears of them.

use super::{I18N, Key, PluralKey, catalog};
use crate::call::shown::PersonAudio;

/// Join, on the stage.
pub(crate) fn call_join() -> &'static str {
    text!("call.join")
}

/// Join's spoken name: how you arrive. The camera isn't said: calls are voice only for now.
pub(crate) fn call_join_label(mic_on: bool) -> &'static str {
    if mic_on {
        text!("call.join_label.on")
    } else {
        text!("call.join_label.off")
    }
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
