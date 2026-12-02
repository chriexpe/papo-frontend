//! Unit tests for `negotiation.rs`: trickle ICE matching, loopback filtering, and SSRC-first
//! track resolution against a remote SDP.

use super::*;

#[test]
fn trickle_ice_checks_mid_and_index_together() {
    gst::init().unwrap();
    let sdp = sdp::SDPMessage::parse_buffer(
        b"v=0\r\nm=audio 9 RTP/AVP 111\r\na=mid:audio\r\nm=video 9 RTP/AVP 96\r\na=mid:video\r\n",
    )
    .unwrap();
    let mut candidate = Candidate {
        text: String::new(),
        mid: Some("video".into()),
        index: None,
    };
    assert_eq!(candidate_index(&sdp, &candidate), Some(1));
    for index in [0, 2, -1] {
        candidate.index = Some(index);
        assert_eq!(candidate_index(&sdp, &candidate), None);
    }
    candidate.index = Some(1);
    assert_eq!(candidate_index(&sdp, &candidate), Some(1));
}

#[test]
fn local_ice_omits_loopback_candidates() {
    assert!(loopback("candidate:x 1 UDP 1 127.0.0.1 9 typ host"));
    assert!(loopback("candidate:x 1 UDP 1 ::1 9 typ host"));
    assert!(!loopback("candidate:x 1 UDP 1 192.0.2.1 9 typ host"));
}

#[test]
fn late_receive_pads_resolve_by_ssrc_when_transceiver_falls_back_to_bundle_head() {
    gst::init().unwrap();
    let text = concat!(
        "v=0\r\n",
        "m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n",
        "a=mid:audio0\r\n",
        "a=recvonly\r\n",
        "m=video 9 UDP/TLS/RTP/SAVPF 96\r\n",
        "a=mid:video1\r\n",
        "a=extmap:14 urn:papo:rtp-hdrext:video-route-v1\r\n",
        "a=msid:papo-video papo-video-0\r\n",
        "a=ssrc:4273990922 msid:papo-video papo-video-0\r\n",
        "m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n",
        "a=mid:audio2\r\n",
        "a=ssrc:1755995719 msid:papo-screen-audio papo-screen-audio-1\r\n",
        "m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n",
        "a=mid:audio3\r\n",
        "a=msid:papo-audio papo-audio-0\r\n",
        "a=ssrc\r\n",
        "a=ssrc:not-a-number msid:papo-audio bogus\r\n",
        "m=audio 0 UDP/TLS/RTP/SAVPF 111\r\n",
        "a=mid:audio4\r\n",
        "a=ssrc:2222222222 msid:papo-audio papo-audio-rejected\r\n",
    );
    let sdp = sdp::SDPMessage::parse_buffer(text.as_bytes()).unwrap();
    // After sender-timeout, webrtcbin reports mline 0 (the sendonly mic) for late pads.
    assert!(matches!(
        resolve_track(&sdp, Some(4273990922), Some("video"), Some(0)),
        Some(ReceiveTrack::Video {
            ref id,
            route_extension: Some(14),
        }) if id == "papo-video-0"
    ));
    assert!(matches!(
        resolve_track(&sdp, Some(1755995719), Some("audio"), Some(0)),
        Some(ReceiveTrack::Audio(ref id)) if id == "papo-screen-audio-1"
    ));
    // SSRC resolves even when the pad has no transceiver mline.
    assert!(matches!(
        resolve_track(&sdp, Some(1755995719), Some("audio"), None),
        Some(ReceiveTrack::Audio(ref id)) if id == "papo-screen-audio-1"
    ));
    // Prefix of an SSRC does not match; unknown SSRC on mline 0 stays None.
    assert!(resolve_track(&sdp, Some(175599571), Some("audio"), Some(0)).is_none());
    // Peers without a=ssrc (or pads without ssrc caps) fall back to the transceiver's m-line.
    assert!(matches!(
        resolve_track(&sdp, Some(99999), Some("audio"), Some(3)),
        Some(ReceiveTrack::Audio(ref id)) if id == "papo-audio-0"
    ));
    assert!(matches!(
        resolve_track(&sdp, None, Some("audio"), Some(3)),
        Some(ReceiveTrack::Audio(ref id)) if id == "papo-audio-0"
    ));
    // Rejected m-lines (port 0) and media-kind mismatches are ignored rather than mis-attached.
    assert!(resolve_track(&sdp, Some(2222222222), Some("audio"), Some(4)).is_none());
    assert!(resolve_track(&sdp, Some(4273990922), Some("audio"), Some(0)).is_none());
    assert!(resolve_track(&sdp, None, Some("video"), Some(3)).is_none());
}
