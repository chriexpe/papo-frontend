//! Verifies ICE credentials, SDP and ICE candidates are redacted in `Debug` output
//! (`media_messages.rs`).

use super::{
    media_messages::{MediaCommand, MediaReport, MediaReportKind},
    media_port::IceServerConfig,
};
use crate::calls::CallAttemptId;

#[test]
fn ice_server_and_signalling_debug_redacts_secrets() {
    let server = IceServerConfig {
        urls: vec!["turn:turn.example:3478".into()],
        username: Some("1790000000:user-secret".into()),
        credential: Some("super-secret-turn-hmac+abc/==".into()),
    };
    let debug = format!("{server:?}");
    assert!(!debug.contains("super-secret-turn-hmac"));
    assert!(!debug.contains("user-secret"));
    assert!(!debug.contains("turn.example"));

    let offer = MediaCommand::RemoteOffer {
        sdp: "a=ice-pwd:verysecretpassword".into(),
    };
    assert!(!format!("{offer:?}").contains("verysecretpassword"));

    let cand = MediaReport {
        attempt: CallAttemptId::from_raw(1),
        kind: MediaReportKind::LocalIceCandidate {
            candidate: "candidate:1 1 UDP 2122260223 192.0.2.1 54321 typ host".into(),
            sdp_mid: Some("0".into()),
            sdp_mline_index: Some(0),
        },
    };
    assert!(!format!("{cand:?}").contains("192.0.2.1"));
}
