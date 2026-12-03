//! The strings of recording a voice message from the composer (the recorder Christian approved
//! on 2026-12-03, `docs/design.md` §3 Composer): the 🎙 squircle and its Stop, the recorder's
//! Discard and spoken label, and what the notice pill says when a recording didn't start, ended
//! early or kept nothing. The catalog entries are `record.*`.

use super::{I18N, Key, catalog};

/// 🎙's label: what pressing it does.
pub(crate) fn record_button() -> &'static str {
    text!("record.button")
}

/// ■'s label, in 🎙's place while recording.
pub(crate) fn record_stop() -> &'static str {
    text!("record.stop")
}

/// ✕'s label on the recorder.
pub(crate) fn record_cancel() -> &'static str {
    text!("record.cancel")
}

/// The recorder as assistive technology names it: "Recording, 0:07".
pub(crate) fn record_label(time: &str) -> String {
    template!("record.label", "time" => time)
}

/// The recorder while its last audio is written.
pub(crate) fn record_finishing() -> &'static str {
    text!("record.finishing")
}

pub(crate) fn record_no_microphone() -> &'static str {
    text!("record.no_microphone")
}

pub(crate) fn record_microphone_busy() -> &'static str {
    text!("record.microphone_busy")
}

pub(crate) fn record_device_failed() -> &'static str {
    text!("record.device_failed")
}

pub(crate) fn record_unsupported() -> &'static str {
    text!("record.unsupported")
}

pub(crate) fn record_lost() -> &'static str {
    text!("record.lost")
}

pub(crate) fn record_empty() -> &'static str {
    text!("record.empty")
}

pub(crate) fn record_in_call() -> &'static str {
    text!("record.in_call")
}

/// Files offered while the conversation records: the notice, and the drop card.
pub(crate) fn record_finish_first() -> &'static str {
    text!("record.finish_first")
}

/// 🎙 pressed while the last recording still writes its end.
pub(crate) fn record_still_finishing() -> &'static str {
    text!("record.still_finishing")
}

pub(crate) fn record_call_took() -> &'static str {
    text!("record.call_took")
}

/// The recording reached what the message had room for: "… at the 100 MB limit."
pub(crate) fn record_limit(size: &str) -> String {
    template!("record.limit", "size" => size)
}

/// A recording stopped by leaving its conversation was kept there: "… kept in #general."
pub(crate) fn record_kept_in(place: &str) -> String {
    template!("record.kept_in", "place" => place)
}
