//! The connection's measurements over each statistics window, for the SDK's connection quality
//! (`ConnectionMetrics`): read from the same statistics reply as the round trip
//! (`round_trip.rs`), every window while the transport is connected. When the statistics are
//! asked for is `engine.rs`'s; what is weak is the SDK's.
//!
//! What webrtcbin 1.28 gives (read on this host): for each line sent, `outbound-rtp`
//! `bytes-sent`; for the voice line, the server's last receiver report as `remote-inbound-rtp`
//! `round-trip-time` (seconds) and, in its `gst-rtpsource-stats`, the highest sequence number
//! the server received (`rb-exthighestseq`) and the packets it lost (`rb-packetslost`), both
//! cumulative and from the same report, so a window without a new report has nothing to measure
//! rather than none lost; for each
//! voice line received, `inbound-rtp` `jitter` (seconds) and its RTP source's own
//! `packets-received` and `packets-lost` (`gst-rtpsource-stats`, cumulative). The entry's own
//! `packets-lost` mirrors the jitter buffer's count, which read 0 on a line losing 8 % (measured:
//! the RTP source counted 42 lost of 584 while it said 0), so it isn't used. Loss is over the
//! window: the
//! counters' change since the last reply. A counter that went back (a new source, a reset) or a
//! window with nothing sent or expected gives no measurement, never zero loss. Loss received may
//! include the speaker's own uplink, so the least lossy speaker is taken.

use crate::round_trip::round_trip_ms;
use gstreamer as gst;
use gstreamer_webrtc::WebRTCStatsType;
use papo_sdk::{
    CallAttemptId, ConnectionMetrics, MediaReport, MediaReportKind, MediaReportSink,
    MediaTransportState,
};
use std::{collections::BTreeMap, time::Instant};

#[derive(Default)]
pub(crate) struct TransportMetrics {
    connected: bool,
    /// The counters at the last reply on this connection.
    last: Option<Counters>,
}

/// One reply's cumulative counters.
#[derive(Clone, Debug, PartialEq)]
struct Counters {
    at: Instant,
    /// The voice line sent, as the server's last report has it: the highest sequence number
    /// received (extended), and the packets lost.
    sent_packets: Option<u64>,
    sent_lost: Option<i64>,
    /// Bytes sent on every line.
    sent_bytes: u64,
    /// Each voice line received, by SSRC: packets received and lost.
    received: BTreeMap<u32, (u64, i64)>,
}

impl TransportMetrics {
    /// Follows the transport: windows are measured only within one connection.
    pub fn transport(&mut self, state: MediaTransportState) {
        self.connected = state == MediaTransportState::Connected;
        if !self.connected {
            self.last = None;
        }
    }

    /// Reports the window ending with `stats`, read at `now`, with the uplink estimate while
    /// adaptation is active. The first reply of a connection only starts a window. Never waits:
    /// a full queue drops the window, and the next one follows.
    pub fn deliver(
        &mut self,
        stats: &gst::StructureRef,
        now: Instant,
        estimate_bps: Option<u32>,
        attempt: CallAttemptId,
        reports: &MediaReportSink,
    ) {
        if !self.connected {
            return;
        }
        let counters = Counters::read(stats, now);
        let window = self
            .last
            .as_ref()
            .map(|before| measure(before, &counters, stats, estimate_bps));
        self.last = Some(counters);
        if let Some(metrics) = window {
            let kind = MediaReportKind::ConnectionMetrics(metrics);
            let _ = reports.try_send(MediaReport { attempt, kind });
        }
    }
}

impl Counters {
    fn read(stats: &gst::StructureRef, at: Instant) -> Self {
        let mut counters = Self {
            at,
            sent_packets: None,
            sent_lost: None,
            sent_bytes: 0,
            received: BTreeMap::new(),
        };
        for entry in entries(stats) {
            let audio = entry.get::<&str>("kind").is_ok_and(|kind| kind == "audio");
            match entry.get::<WebRTCStatsType>("type") {
                Ok(WebRTCStatsType::OutboundRtp) => {
                    counters.sent_bytes += entry.get::<u64>("bytes-sent").unwrap_or(0);
                }
                Ok(WebRTCStatsType::RemoteInboundRtp) if audio => {
                    let report = entry
                        .get::<gst::Structure>("gst-rtpsource-stats")
                        .ok()
                        .filter(|report| report.get::<bool>("have-rb") == Ok(true));
                    if let Some(report) = report.as_ref() {
                        counters.sent_packets =
                            report.get::<u32>("rb-exthighestseq").ok().map(u64::from);
                        counters.sent_lost =
                            report.get::<i32>("rb-packetslost").ok().map(i64::from);
                    }
                }
                Ok(WebRTCStatsType::InboundRtp) if audio => {
                    let source = entry.get::<gst::Structure>("gst-rtpsource-stats");
                    let counted = source.as_ref().ok().and_then(|source| {
                        Some((
                            source.get::<u64>("packets-received").ok()?,
                            i64::from(source.get::<i32>("packets-lost").ok()?),
                        ))
                    });
                    if let (Ok(ssrc), Some(counted)) = (entry.get::<u32>("ssrc"), counted) {
                        counters.received.insert(ssrc, counted);
                    }
                }
                _ => {}
            }
        }
        counters
    }
}

/// The statistics reply's entries.
fn entries(stats: &gst::StructureRef) -> impl Iterator<Item = gst::Structure> + '_ {
    stats
        .iter()
        .filter_map(|(_, value)| value.get::<gst::Structure>().ok())
}

/// The window from `before` to `now`; `stats` is the reply `now` was read from.
fn measure(
    before: &Counters,
    now: &Counters,
    stats: &gst::StructureRef,
    estimate_bps: Option<u32>,
) -> ConnectionMetrics {
    let sent_loss = match (
        before.sent_packets.zip(before.sent_lost),
        now.sent_packets.zip(now.sent_lost),
    ) {
        (Some((sent_before, lost_before)), Some((sent_now, lost_now))) => {
            let sent = sent_now.checked_sub(sent_before);
            let lost = u64::try_from(lost_now - lost_before).ok();
            sent.zip(lost).and_then(|(sent, lost)| permille(lost, sent))
        }
        _ => None,
    };
    let received_loss = now
        .received
        .iter()
        .filter_map(|(ssrc, &(received_now, lost_now))| {
            let &(received_before, lost_before) = before.received.get(ssrc)?;
            let received = received_now.checked_sub(received_before)?;
            let lost = u64::try_from(lost_now - lost_before).ok()?;
            permille(lost, received + lost)
        })
        .min();
    let seconds = now.at.duration_since(before.at).as_secs_f64();
    let sent_bps = now
        .sent_bytes
        .checked_sub(before.sent_bytes)
        .filter(|_| seconds > 0.0)
        .map(|bytes| rounded_u32(bytes as f64 * 8.0 / seconds));
    ConnectionMetrics::new(
        round_trip_ms(stats),
        (sent_loss, received_loss),
        received_jitter_ms(stats, before, now),
        (sent_bps, estimate_bps),
    )
}

/// `part` of `whole` in thousandths, at most 1000; `None` for an empty `whole`.
fn permille(part: u64, whole: u64) -> Option<u16> {
    if whole == 0 {
        return None;
    }
    let thousandths = (part.saturating_mul(1000) / whole).min(1000);
    u16::try_from(thousandths).ok()
}

/// The least jitter of the voice lines that received packets in the window, in milliseconds.
fn received_jitter_ms(stats: &gst::StructureRef, before: &Counters, now: &Counters) -> Option<u32> {
    entries(stats)
        .filter(|entry| entry.get::<WebRTCStatsType>("type") == Ok(WebRTCStatsType::InboundRtp))
        .filter(|entry| entry.get::<&str>("kind").is_ok_and(|kind| kind == "audio"))
        .filter(|entry| {
            entry.get::<u32>("ssrc").is_ok_and(|ssrc| {
                let received = |counters: &Counters| counters.received.get(&ssrc).map(|c| c.0);
                received(now) > received(before)
            })
        })
        .filter_map(|entry| entry.get::<f64>("jitter").ok())
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| rounded_u32(seconds * 1_000.0))
        .min()
}

/// A non-negative, finite `value` rounded to a `u32`.
fn rounded_u32(value: f64) -> u32 {
    let rounded = value.round().clamp(0.0, f64::from(u32::MAX));
    // In range: clamped to u32's.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rounded = rounded as u32;
    rounded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// One voice line received.
    struct Heard {
        ssrc: u32,
        received: u64,
        lost: i64,
        jitter_s: f64,
    }

    /// A statistics reply shaped as webrtcbin 1.28 gives one (measured): the voice line sent
    /// (packets, bytes, the server's loss and round trip), a camera line's bytes, the voice heard.
    fn stats(sent: u64, sent_lost: Option<i64>, heard: &[Heard]) -> gst::Structure {
        gst::init().unwrap();
        let mut reply = gst::Structure::builder("application/x-webrtc-stats")
            .field(
                "rtp-outbound-stream-stats_1",
                gst::Structure::builder("outbound-rtp")
                    .field("type", WebRTCStatsType::OutboundRtp)
                    .field("kind", "audio")
                    .field("packets-sent", sent)
                    .field("bytes-sent", sent * 100)
                    .build(),
            )
            .field(
                "rtp-outbound-stream-stats_2",
                gst::Structure::builder("outbound-rtp")
                    .field("type", WebRTCStatsType::OutboundRtp)
                    .field("kind", "video")
                    .field("packets-sent", sent)
                    .field("bytes-sent", sent * 1_000)
                    .build(),
            );
        if let Some(lost) = sent_lost {
            reply = reply.field(
                "rtp-remote-inbound-stream-stats_1",
                gst::Structure::builder("remote-inbound-rtp")
                    .field("type", WebRTCStatsType::RemoteInboundRtp)
                    .field("kind", "audio")
                    .field("packets-lost", lost)
                    .field("round-trip-time", 0.040f64)
                    .field(
                        "gst-rtpsource-stats",
                        gst::Structure::builder("application/x-rtp-source-stats")
                            .field("have-rb", true)
                            .field("rb-exthighestseq", u32::try_from(sent).unwrap())
                            .field("rb-packetslost", i32::try_from(lost).unwrap())
                            .build(),
                    )
                    .build(),
            );
        }
        for line in heard {
            reply = reply.field(
                format!("rtp-inbound-stream-stats_{}", line.ssrc),
                gst::Structure::builder("inbound-rtp")
                    .field("type", WebRTCStatsType::InboundRtp)
                    .field("kind", "audio")
                    .field("ssrc", line.ssrc)
                    // What the jitter buffer counted, unreliable (see the module's doc).
                    .field("packets-received", line.received)
                    .field("packets-lost", 0i64)
                    .field("jitter", line.jitter_s)
                    .field(
                        "gst-rtpsource-stats",
                        gst::Structure::builder("application/x-rtp-source-stats")
                            .field("packets-received", line.received)
                            .field("packets-lost", i32::try_from(line.lost).unwrap())
                            .build(),
                    )
                    .build(),
            );
        }
        reply.build()
    }

    fn heard(ssrc: u32, received: u64, lost: i64, jitter_s: f64) -> Heard {
        Heard {
            ssrc,
            received,
            lost,
            jitter_s,
        }
    }

    /// The window between two replies two seconds apart.
    fn window(before: &gst::Structure, after: &gst::Structure) -> ConnectionMetrics {
        let start = Instant::now();
        let counters = Counters::read(before, start);
        let later = Counters::read(after, start + Duration::from_secs(2));
        measure(&counters, &later, after, Some(900_000))
    }

    #[test]
    fn loss_jitter_and_rate_are_measured_over_the_window() {
        let before = stats(1_000, Some(10), &[heard(7, 900, 5, 0.001)]);
        let after = stats(1_100, Some(13), &[heard(7, 994, 11, 0.0125)]);
        let metrics = window(&before, &after);
        assert_eq!(metrics.sent_loss_permille, Some(30));
        // 6 lost of 100 expected.
        assert_eq!(metrics.received_loss_permille, Some(60));
        assert_eq!(metrics.received_jitter_ms, Some(13));
        assert_eq!(metrics.round_trip_ms, Some(40));
        // 100 packets of 100 bytes on voice and 1 000 on video, in 2 s.
        assert_eq!(metrics.sent_bps, Some(440_000));
        assert_eq!(metrics.estimate_bps, Some(900_000));
    }

    #[test]
    fn the_least_lossy_speaker_is_taken() {
        let before = stats(
            1_000,
            Some(0),
            &[heard(7, 900, 0, 0.001), heard(8, 900, 0, 0.030)],
        );
        let after = stats(
            1_100,
            Some(0),
            &[heard(7, 980, 20, 0.002), heard(8, 999, 1, 0.050)],
        );
        let metrics = window(&before, &after);
        assert_eq!(metrics.received_loss_permille, Some(10));
        assert_eq!(metrics.received_jitter_ms, Some(2));
    }

    #[test]
    fn nothing_measured_is_not_zero_loss() {
        // No receiver report yet, nobody heard.
        let quiet = window(&stats(1_000, None, &[]), &stats(1_100, None, &[]));
        assert_eq!(quiet.sent_loss_permille, None);
        assert_eq!(quiet.received_loss_permille, None);
        assert_eq!(quiet.received_jitter_ms, None);
        // Nothing sent or heard in the window.
        let still = window(
            &stats(1_000, Some(3), &[heard(7, 900, 5, 0.001)]),
            &stats(1_000, Some(3), &[heard(7, 900, 5, 0.001)]),
        );
        assert_eq!(still.sent_loss_permille, None);
        assert_eq!(still.received_loss_permille, None);
        assert_eq!(still.received_jitter_ms, None);
    }

    #[test]
    fn a_counter_that_went_back_is_not_measured() {
        let before = stats(1_000, Some(30), &[heard(7, 900, 5, 0.001)]);
        let reset = stats(50, Some(0), &[heard(7, 40, 0, 0.001)]);
        let metrics = window(&before, &reset);
        assert_eq!(metrics.sent_loss_permille, None);
        assert_eq!(metrics.received_loss_permille, None);
        assert_eq!(metrics.sent_bps, None);
    }

    #[test]
    fn a_new_speaker_is_measured_from_its_second_window() {
        let before = stats(1_000, Some(0), &[]);
        let after = stats(1_100, Some(0), &[heard(9, 100, 50, 0.001)]);
        assert_eq!(window(&before, &after).received_loss_permille, None);
    }

    #[test]
    fn windows_are_reported_only_within_a_connection() {
        let (sink, mut queue) = MediaReportSink::channel(8);
        let attempt = CallAttemptId::from_raw(1);
        let mut metrics = TransportMetrics::default();
        let start = Instant::now();
        let reply = stats(1_000, Some(0), &[]);
        metrics.deliver(&reply, start, None, attempt, &sink);
        metrics.transport(MediaTransportState::Connected);
        metrics.deliver(&reply, start, None, attempt, &sink);
        assert!(
            queue.try_recv().is_err(),
            "a first reply only starts a window"
        );
        let later = stats(1_100, Some(0), &[]);
        metrics.deliver(&later, start + Duration::from_secs(2), None, attempt, &sink);
        assert!(queue.try_recv().is_ok());
        metrics.transport(MediaTransportState::Disconnected);
        metrics.transport(MediaTransportState::Connected);
        metrics.deliver(&later, start + Duration::from_secs(4), None, attempt, &sink);
        assert!(
            queue.try_recv().is_err(),
            "a new connection starts a new window"
        );
    }
}
