//! The connection's round trip to the server, for the call's pill ("Lumen · 32 ms"): read from
//! the peer's statistics every few seconds while the transport is connected, and reported when
//! it changes. When it is read, and where the report goes, is `engine.rs`'s.
//!
//! The server's RTCP receiver reports on the microphone's line give it, as webrtcbin's
//! `round-trip-time` (seconds) on the audio entry of type `remote-inbound-rtp`. That reads 0
//! until a report answers one of the call's own sender reports (measured: about half a second
//! after connecting), so 0 means not yet measured. The line sends silence while muted, so the
//! reports should go on then; that was not measured. The statistics are asked for without
//! waiting: the reply arrives on a channel of one, so a slow reply never holds up the call and
//! replies never pile up.

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_webrtc::WebRTCStatsType;
use papo_sdk::{MediaReportKind, MediaTransportState};
use tokio::sync::mpsc;

/// How often the round trip is read: the server reports about once a second.
pub(crate) const ROUND_TRIP_PERIOD: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) struct RoundTrip {
    replies_tx: mpsc::Sender<gst::Structure>,
    replies: mpsc::Receiver<gst::Structure>,
    connected: bool,
    /// The last round trip reported, in milliseconds, on this connection.
    reported_ms: Option<u32>,
}

impl Default for RoundTrip {
    fn default() -> Self {
        let (replies_tx, replies) = mpsc::channel(1);
        Self {
            replies_tx,
            replies,
            connected: false,
            reported_ms: None,
        }
    }
}

impl RoundTrip {
    /// Follows the transport: the round trip is read only while connected, and a new
    /// connection is reported anew.
    pub fn transport(&mut self, state: MediaTransportState) {
        self.connected = state == MediaTransportState::Connected;
        if !self.connected {
            self.reported_ms = None;
        }
    }

    /// Asks `peer` for its statistics, if connected; the reply comes through [`Self::reply`].
    pub fn ask(&self, peer: &gst::Element) {
        if !self.connected {
            return;
        }
        let replies = self.replies_tx.clone();
        let promise = gst::Promise::with_change_func(move |reply| {
            if let Ok(Some(stats)) = reply {
                // Full: a reply is already waiting, and this one is no newer in any way that
                // matters.
                let _ = replies.try_send(stats.to_owned());
            }
        });
        peer.emit_by_name::<()>("get-stats", &[&None::<gst::Pad>, &promise]);
    }

    /// The next statistics reply.
    pub async fn reply(&mut self) -> Option<gst::Structure> {
        self.replies.recv().await
    }

    /// The report for `stats`, when it holds a round trip other than the last one reported.
    pub fn report(&mut self, stats: &gst::StructureRef) -> Option<MediaReportKind> {
        let measured = round_trip_ms(stats).filter(|_| self.connected)?;
        if self.reported_ms == Some(measured) {
            return None;
        }
        self.reported_ms = Some(measured);
        Some(MediaReportKind::RoundTrip {
            round_trip_ms: measured,
        })
    }
}

/// The round trip in `stats`, in whole milliseconds, once measured: the audio line's, the
/// longest if there are several.
fn round_trip_ms(stats: &gst::StructureRef) -> Option<u32> {
    stats
        .iter()
        .filter_map(|(_, value)| value.get::<gst::Structure>().ok())
        // A line the call sends, as the far end reports it.
        .filter(|entry| {
            entry.get::<WebRTCStatsType>("type") == Ok(WebRTCStatsType::RemoteInboundRtp)
        })
        .filter(|entry| entry.get::<&str>("kind").is_ok_and(|kind| kind == "audio"))
        .filter_map(|entry| entry.get::<f64>("round-trip-time").ok())
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map(|seconds| {
            let ms = (seconds * 1_000.0).round().min(f64::from(u32::MAX));
            // In range: finite, positive and at most u32::MAX.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let ms = ms as u32;
            ms
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A statistics reply as webrtcbin 1.28 gives one in a call (measured), with the line's
    /// round trip in seconds.
    fn stats(audio_seconds: f64) -> gst::Structure {
        gst::init().unwrap();
        let entry = |kind: &str, seconds: f64| {
            gst::Structure::builder("remote-inbound-rtp")
                .field("type", WebRTCStatsType::RemoteInboundRtp)
                .field("kind", kind)
                .field("packets-lost", 0i64)
                .field("fraction-lost", 0.0f64)
                .field("round-trip-time", seconds)
                .build()
        };
        gst::Structure::builder("application/x-webrtc-stats")
            .field(
                "transport-stats_sink_0",
                gst::Structure::builder("transport")
                    .field("type", WebRTCStatsType::Transport)
                    .build(),
            )
            .field(
                "rtp-remote-inbound-stream-stats_1",
                entry("audio", audio_seconds),
            )
            // A camera's line: the server reports it without a round trip.
            .field("rtp-remote-inbound-stream-stats_2", entry("video", 0.0))
            .build()
    }

    fn connected() -> RoundTrip {
        let mut round_trip = RoundTrip::default();
        round_trip.transport(MediaTransportState::Connected);
        round_trip
    }

    #[test]
    fn the_audio_line_s_round_trip_is_read_in_milliseconds() {
        assert_eq!(round_trip_ms(&stats(0.0324)), Some(32));
        // Loopback: well under a millisecond, still a measurement.
        assert_eq!(round_trip_ms(&stats(0.000_396_728_515_625)), Some(0));
    }

    #[test]
    fn nothing_is_measured_before_the_server_answers_a_sender_report() {
        assert_eq!(round_trip_ms(&stats(0.0)), None);
        assert_eq!(round_trip_ms(&gst::Structure::new_empty("empty")), None);
    }

    #[test]
    fn a_round_trip_is_reported_once_per_change_and_only_while_connected() {
        let mut round_trip = connected();
        assert!(matches!(
            round_trip.report(&stats(0.032)),
            Some(MediaReportKind::RoundTrip { round_trip_ms: 32 })
        ));
        assert!(round_trip.report(&stats(0.0321)).is_none());
        assert!(round_trip.report(&stats(0.040)).is_some());

        round_trip.transport(MediaTransportState::Disconnected);
        assert!(round_trip.report(&stats(0.040)).is_none());
        // A new connection reports even the same value again.
        round_trip.transport(MediaTransportState::Connected);
        assert!(round_trip.report(&stats(0.040)).is_some());
    }
}
