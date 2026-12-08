//! The call's shared screen: the source the person shares (the host's, `screen_source.rs`), the
//! capture open for it, and its publication, kept in step by [`Screen::reconcile`].
//!
//! - The capture is open while a share is asked for, once the room's codec (so the encoder and
//!   the capture's format) is known. Another source replaces it on the same line, without an
//!   offer: the line goes on, the new picture starts with a keyframe.
//! - Publishing it is a [`Publication`] (`publication.rs`), as the camera's is: its own line,
//!   made once and kept for the call, the offers that start and stop it, the server's
//!   announcement and suspension for bandwidth.
//! - A share ends, and the engine lets go of its source, when the person stops it, when the
//!   source ends ([`ScreenShareEnd::Ended`]: the system's stop, a closed window; also a source
//!   that worked and then broke, which is how a revoked stream reads), and when it can't be sent
//!   ([`ScreenShareEnd::Failed`]: no encoder, a source that never gave a frame, a broken line,
//!   no announcement in time). It never opens again until a new request. Audio and the camera
//!   are never touched.

use crate::attempt_workers::AttemptWorkers;
use crate::{
    diagnostics,
    graph_events::{Event, EventQueue, OpenedScreen},
    negotiation::Codec,
    publication::{Encoder, Feed, Host, Publication, Steps},
    screen_capture::ScreenCapture,
    screen_source::HostScreen,
    send_line::LineStart,
    send_rate::VideoTarget,
    video_encoder::{VideoContent, VideoEncoder},
};
use gstreamer as gst;
use papo_sdk::{MediaReportKind, ScreenShareEnd, ScreenSource};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

/// A screen's bitrate until the send-rate owner fits it, in bits per second: the owner takes the
/// share over once an offer publishes it, before its packets leave.
const START_BPS: u32 = 600_000;
/// A screen's frame rate at most.
const MAX_FRAMES_PER_SECOND: u32 = 30;

pub(crate) struct Screen {
    capture_workers: AttemptWorkers,
    /// The source of the share asked for, while it is asked for and hasn't ended.
    source: Option<Arc<dyn ScreenSource>>,
    /// The latest `SetScreenShare` request, named by the share's end.
    request: u64,
    encoder: Encoder,
    // Before the publication: the capture feeds its line.
    capture: Option<OpenCapture>,
    /// In-flight non-blocking source open on a blocking worker, fenced by `serial`.
    opening: Option<PendingOpen>,
    publication: Publication,
    events: EventQueue,
    /// Numbers each capture opened, so the end of an earlier one is ignored.
    serial: u64,
}

/// Terminal screen capture event observed before `Event::ScreenOpened` arrived.
#[derive(Clone, Copy)]
enum PendingTerminal {
    Ended,
    Failed { flowed: bool },
}

struct PendingOpen {
    serial: u64,
    source: Arc<dyn ScreenSource>,
    cancelled: Option<Arc<AtomicBool>>,
    terminal: Option<PendingTerminal>,
}

impl PendingOpen {
    /// Disarms cancellation once the capture is installed so runtime errors and EOS keep firing.
    fn disarm(&mut self) {
        self.cancelled = None;
    }
}

impl Drop for PendingOpen {
    fn drop(&mut self) {
        if let Some(cancelled) = &self.cancelled {
            cancelled.store(true, Ordering::Release);
        }
    }
}

struct OpenCapture {
    capture: ScreenCapture,
    /// The source it captures; the engine's hold on it.
    source: Arc<dyn ScreenSource>,
    serial: u64,
}

impl Screen {
    pub fn new(events: EventQueue, capture_workers: AttemptWorkers) -> Self {
        Self {
            capture_workers,
            source: None,
            request: 0,
            encoder: Encoder::NotYet,
            capture: None,
            opening: None,
            publication: Publication::new(
                events.clone(),
                Event::ScreenFlowing,
                Event::ScreenStalled,
            ),
            events,
            serial: 0,
        }
    }

    /// The room's codec is known: chooses its encoder and so the capture's format.
    pub fn set_codec(&mut self, codec: Codec) {
        self.encoder = Encoder::choose(codec);
    }

    /// Shares `source` from now on, or stops sharing (`None`), as request `request`.
    pub fn set_share(&mut self, source: Option<Arc<dyn ScreenSource>>, request: u64) {
        self.source = source;
        self.request = request;
    }

    /// Opens, attaches, detaches and closes what the share needs now.
    pub async fn reconcile(&mut self, host: &Host<'_>) -> Steps {
        let mut steps = Steps::default();
        let Some(source) = self.source.clone() else {
            self.cancel_opening();
            let feed = self.capture.as_mut().map(|open| &mut open.capture);
            // At once, even while an answer is awaited: nothing is sent once stopped.
            self.publication
                .stop(feed, host.negotiated, &mut steps)
                .await;
            self.capture = None;
            return steps;
        };
        if self
            .capture
            .as_ref()
            .is_some_and(|open| !Arc::ptr_eq(&open.source, &source))
        {
            // Another screen on the same line: no offer, the server keeps the publication.
            let feed = self.capture.as_mut().map(|open| &mut open.capture);
            self.publication.pause(feed).await;
            self.capture = None;
        }
        let (codec, format) = match &self.encoder {
            Encoder::Chosen { codec, encoder } => (*codec, encoder.raw_format()),
            Encoder::Missing => return self.end(ScreenShareEnd::Failed, host.negotiated, steps),
            // The capture's format comes with the codec: it waits for it.
            Encoder::NotYet => return steps,
        };
        if self.capture.is_none() {
            let matching_pending = self
                .opening
                .as_ref()
                .is_some_and(|pending| Arc::ptr_eq(&pending.source, &source));
            if !matching_pending {
                self.cancel_opening();
                let Some(element) = source
                    .as_any()
                    .downcast_ref::<HostScreen>()
                    .and_then(|screen| screen.element().ok())
                else {
                    return self.end(ScreenShareEnd::Failed, host.negotiated, steps);
                };
                self.serial += 1;
                let serial = self.serial;
                let cancelled = Arc::new(AtomicBool::new(false));
                let task_cancelled = Arc::clone(&cancelled);
                let events = self.events.clone();
                let source_hold = Arc::clone(&source);
                self.opening = Some(PendingOpen {
                    serial,
                    source,
                    cancelled: Some(cancelled),
                    terminal: None,
                });
                self.capture_workers.spawn_blocking(move || {
                    let result = ScreenCapture::open(
                        element,
                        format,
                        events.clone(),
                        serial,
                        Arc::clone(&task_cancelled),
                    );
                    if task_cancelled.load(Ordering::Acquire) {
                        drop(result);
                        drop(source_hold);
                        return;
                    }
                    events.push(Event::ScreenOpened(OpenedScreen {
                        serial,
                        result,
                        source: source_hold,
                    }));
                });
            }
            return steps;
        }
        let Some(open) = self.capture.as_mut() else {
            return steps;
        };
        if self.publication.suspended() {
            self.publication.pause(Some(&mut open.capture)).await;
        } else if host.negotiated {
            let Encoder::Chosen { encoder, .. } = &self.encoder else {
                return steps;
            };
            let start = LineStart {
                size: None,
                bitrate_bps: START_BPS,
                content: VideoContent::Screen,
                max_frames_per_second: Some(MAX_FRAMES_PER_SECOND),
            };
            let published = self.publication.publish(
                host,
                (codec, encoder),
                start,
                &mut open.capture,
                &mut steps,
            );
            if published.is_err() {
                return self.end(ScreenShareEnd::Failed, host.negotiated, steps);
            }
        }
        steps
    }

    /// Completes a non-blocking screen capture open if it still matches the current share; stale
    /// or cancelled opens drop their capture pipeline (and then release the source) off-loop.
    pub fn finish_open(&mut self, opened: OpenedScreen, host: &Host<'_>) -> Steps {
        let steps = Steps::default();
        let current = self.opening.as_ref().is_some_and(|pending| {
            pending.serial == opened.serial
                && self
                    .source
                    .as_ref()
                    .is_some_and(|source| Arc::ptr_eq(source, &pending.source))
        });
        if !current {
            self.capture_workers.spawn_blocking(move || drop(opened));
            return steps;
        }
        let Some(mut pending) = self.opening.take() else {
            self.capture_workers.spawn_blocking(move || drop(opened));
            return steps;
        };
        match &self.encoder {
            Encoder::Chosen { .. } => {}
            Encoder::Missing => {
                self.capture_workers.spawn_blocking(move || drop(opened));
                return self.end(ScreenShareEnd::Failed, host.negotiated, steps);
            }
            Encoder::NotYet => {
                self.capture_workers.spawn_blocking(move || drop(opened));
                return steps;
            }
        }
        if let Some(terminal) = pending.terminal {
            let capture_flowed = opened.result.as_ref().is_ok_and(ScreenCapture::flowed);
            let end = match terminal {
                PendingTerminal::Ended if opened.result.is_ok() => {
                    diagnostics::screen_source_ended();
                    ScreenShareEnd::Ended
                }
                PendingTerminal::Failed { flowed } if flowed || capture_flowed => {
                    ScreenShareEnd::Ended
                }
                PendingTerminal::Ended | PendingTerminal::Failed { .. } => ScreenShareEnd::Failed,
            };
            self.capture_workers.spawn_blocking(move || drop(opened));
            return self.end(end, host.negotiated, steps);
        }
        match opened.result {
            Ok(capture) => {
                pending.disarm();
                self.capture = Some(OpenCapture {
                    capture,
                    source: opened.source,
                    serial: pending.serial,
                });
                steps
            }
            Err(_) => self.end(ScreenShareEnd::Failed, host.negotiated, steps),
        }
    }

    fn cancel_opening(&mut self) {
        self.opening = None;
    }

    /// The source of capture `serial` ended; retained on `PendingOpen` if `Event::ScreenOpened`
    /// has not arrived yet, applied immediately if `serial` is the active capture, ignored if
    /// stale.
    pub fn source_ended(&mut self, serial: u64, negotiated: bool) -> Option<Steps> {
        if self
            .capture
            .as_ref()
            .is_some_and(|open| open.serial == serial)
        {
            return Some(self.end(ScreenShareEnd::Ended, negotiated, Steps::default()));
        }
        if let Some(pending) = self
            .opening
            .as_mut()
            .filter(|pending| pending.serial == serial)
        {
            pending.terminal.get_or_insert(PendingTerminal::Ended);
        }
        None
    }

    /// A bus error posted by the isolated screen capture pipeline for `serial`. Retained on
    /// `PendingOpen` if `Event::ScreenOpened` has not arrived yet, applied immediately if `serial`
    /// is the active capture, ignored if stale.
    pub fn capture_failed(&mut self, serial: u64, flowed: bool, negotiated: bool) -> Option<Steps> {
        if let Some(open) = self.capture.as_ref().filter(|open| open.serial == serial) {
            let end = if flowed || open.capture.flowed() {
                ScreenShareEnd::Ended
            } else {
                ScreenShareEnd::Failed
            };
            return Some(self.end(end, negotiated, Steps::default()));
        }
        if let Some(pending) = self
            .opening
            .as_mut()
            .filter(|pending| pending.serial == serial)
        {
            pending
                .terminal
                .get_or_insert(PendingTerminal::Failed { flowed });
        }
        None
    }

    /// Something the share owns failed: attempts bounded in-line software recovery if the failure
    /// originated from the line's encoder; otherwise a source that worked and broke was taken
    /// away, and anything else failed.
    pub async fn failed_source(
        &mut self,
        graph: &gst::Pipeline,
        source: &gst::Object,
        negotiated: bool,
    ) -> Steps {
        if self.publication.owns_encoder(source)
            && self.publication.can_recover_encoder()
            && let Encoder::Chosen { codec, .. } = &self.encoder
        {
            let codec = *codec;
            if let Ok(software) = VideoEncoder::software(codec) {
                let feed = self.capture.as_mut().map(|open| &mut open.capture);
                if self
                    .publication
                    .recover_encoder(graph, &software, feed)
                    .await
                    .is_ok()
                {
                    self.encoder = Encoder::Chosen {
                        codec,
                        encoder: software,
                    };
                    diagnostics::encoder_recovered("screen");
                    return Steps::default();
                }
            }
        }
        let line_error = self.publication.owns(source);
        let tail_error = self.publication.owns_tail(source);
        let taken_away = self
            .capture
            .as_ref()
            .is_some_and(|open| open.capture.owns(source) && open.capture.flowed());
        let end = if taken_away {
            ScreenShareEnd::Ended
        } else {
            ScreenShareEnd::Failed
        };
        self.end_with(end, line_error, tail_error, negotiated, Steps::default())
    }

    /// The share ends as `end`: the capture closes, the engine lets go of the source, and
    /// publication stops (offered at once if negotiation allows).
    fn end(&mut self, end: ScreenShareEnd, negotiated: bool, steps: Steps) -> Steps {
        self.end_with(end, false, false, negotiated, steps)
    }

    fn end_with(
        &mut self,
        end: ScreenShareEnd,
        line_error: bool,
        tail_error: bool,
        negotiated: bool,
        mut steps: Steps,
    ) -> Steps {
        diagnostics::screen_share_ended(end, self.request);
        self.cancel_opening();
        self.capture = None;
        self.source = None;
        if line_error {
            self.publication
                .fail_line(tail_error, negotiated, &mut steps);
        } else {
            self.publication.fail(negotiated, &mut steps);
        }
        steps.reports.push(MediaReportKind::ScreenShareEnded {
            end,
            request: self.request,
        });
        steps
    }

    /// The line's watch saw the first frame of the capture attached under `watch`; returns
    /// whether that is still the current one, so the share is reconciled (and offered).
    pub fn frames_flowing(&mut self, watch: u64) -> bool {
        let wanted = self.source.is_some();
        self.publication.frames_flowing(watch, wanted)
    }

    /// Whether a first-frame timeout for `watch` still applies to the active share.
    pub fn first_frame_timed_out(&self, watch: u64) -> bool {
        let wanted = self.source.is_some();
        self.publication.first_frame_timed_out(watch, wanted)
    }

    /// Whether the share or its line has `source` among its elements.
    pub fn owns(&self, source: &gst::Object) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|open| open.capture.owns(source))
            || self.publication.owns(source)
    }

    /// Closes the capture and lets go of the source: the call is ending.
    pub fn release(&mut self) {
        self.cancel_opening();
        self.capture = None;
        self.source = None;
    }

    /// The latest `SetScreenShare` request: what this share's reports are about.
    pub fn request(&self) -> u64 {
        self.request
    }

    /// A share is asked for.
    pub fn sharing(&self) -> bool {
        self.source.is_some()
    }

    /// The last offer published the share.
    pub fn published(&self) -> bool {
        self.publication.published()
    }

    /// The server announces this peer's share as `announced`, at `now`.
    pub fn announced(&mut self, announced: bool, now: Instant) {
        self.publication.announced(announced, now);
    }

    /// An answer arrived at `now` (before the share reconciles for it).
    pub fn answered(&mut self, now: Instant) {
        self.publication.answered(now);
    }

    /// The transport connected (`true`) or dropped, at `now`.
    pub fn transport_connected(&mut self, connected: bool, now: Instant) {
        self.publication.transport_connected(connected, now);
    }

    /// The server announces the share.
    pub fn received(&self) -> bool {
        self.publication.received()
    }

    /// The share is still asked for and unannounced at `now`, past its deadline.
    pub fn unannounced_at(&self, now: Instant) -> bool {
        self.publication.unannounced_at(self.sharing(), now)
    }

    /// The share can't be sent: it ends as failed.
    pub fn unannounced(&mut self, negotiated: bool) -> Steps {
        self.end(ScreenShareEnd::Failed, negotiated, Steps::default())
    }

    /// Whether the budget can't carry the share now: nothing is sent.
    pub fn suspended(&self) -> bool {
        self.publication.suspended()
    }

    /// Applies the send-rate owner's `target`; returns whether suspension changed, so the share
    /// must be reconciled.
    pub fn apply(&mut self, target: VideoTarget) -> bool {
        self.publication.apply(target)
    }

    /// What the encoder put out over the last full window, in bits per second.
    pub fn encoded_bps(&mut self, now: Instant) -> Option<u32> {
        let feeding = self
            .capture
            .as_ref()
            .is_some_and(|open| open.capture.feeding());
        self.publication.encoded_bps(now, feeding)
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
