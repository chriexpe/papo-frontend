//! A recording's file name: `audio_{date}_{time}.ogg` in the client's local time, as the web
//! client names its recordings. The backend labels an Ogg `application/ogg` (B-029); the `audio_`
//! name is what makes the web client and the SDK's `AttachmentKind` draw it as audio.

/// The name of a recording started at `started_local`.
pub(super) fn recording_name(started_local: chrono::NaiveDateTime) -> String {
    format!("audio_{}.ogg", started_local.format("%Y%m%d_%H%M%S"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_named_as_the_web_client_names_its_own() {
        let started = chrono::NaiveDate::from_ymd_opt(2026, 12, 3)
            .and_then(|day| day.and_hms_opt(14, 5, 2))
            .unwrap();
        assert_eq!(recording_name(started), "audio_20261203_140502.ogg");
    }
}
