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

use crate::{
    graph_events::Event,
    negotiation::Codec,
    publication::{Encoder, Feed, Host, Publication, Steps},
    screen_capture::ScreenCapture,
    screen_source::HostScreen,
    send_line::LineStart,
    send_rate::VideoTarget,
    video_encoder::VideoContent,
};
use gstreamer as gst;
use papo_sdk::{MediaReportKind, ScreenShareEnd, ScreenSource};
use std::{sync::Arc, time::Instant};
use tokio::sync::mpsc;

/// A screen's bitrate until the send-rate owner fits it, in bits per second: the owner takes the
/// share over once an offer publishes it, before its packets leave.
const START_BPS: u32 = 600_000;
/// A screen's frame rate at most.
const MAX_FRAMES_PER_SECOND: u32 = 30;

pub(crate) struct Screen {
    /// The source of the share asked for, while it is asked for and hasn't ended.
    source: Option<Arc<dyn ScreenSource>>,
    /// The latest `SetScreenShare` request, named by the share's end.
    request: u64,
    encoder: Encoder,
    // Before the publication: the capture feeds its line.
    capture: Option<OpenCapture>,
    publication: Publication,
    events: mpsc::Sender<Event>,
    /// Numbers each capture opened, so the end of an earlier one is ignored.
    serial: u64,
}

struct OpenCapture {
    capture: ScreenCapture,
    /// The source it captures; the engine's hold on it.
    source: Arc<dyn ScreenSource>,
    serial: u64,
}

impl Screen {
    pub fn new(events: mpsc::Sender<Event>) -> Self {
        Self {
            source: None,
            request: 0,
            encoder: Encoder::NotYet,
            capture: None,
            publication: Publication::new(events.clone(), Event::ScreenFlowing),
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
        let Encoder::Chosen { codec, encoder } = &self.encoder else {
            if matches!(self.encoder, Encoder::Missing) {
                return self.end(ScreenShareEnd::Failed, host.negotiated, steps);
            }
            // The capture's format comes with the codec: it waits for it.
            return steps;
        };
        if self.capture.is_none() {
            let Some(element) = source
                .as_any()
                .downcast_ref::<HostScreen>()
                .and_then(|screen| screen.element().ok())
            else {
                return self.end(ScreenShareEnd::Failed, host.negotiated, steps);
            };
            self.serial += 1;
            let Ok(capture) = ScreenCapture::open(
                host.graph,
                element,
                encoder.raw_format(),
                self.events.clone(),
                self.serial,
            ) else {
                return self.end(ScreenShareEnd::Failed, host.negotiated, steps);
            };
            self.capture = Some(OpenCapture {
                capture,
                source,
                serial: self.serial,
            });
        }
        let Some(open) = self.capture.as_mut() else {
            return steps;
        };
        if self.publication.suspended() {
            self.publication.pause(Some(&mut open.capture)).await;
        } else if host.negotiated {
            let start = LineStart {
                size: None,
                bitrate_bps: START_BPS,
                content: VideoContent::Screen,
                max_frames_per_second: Some(MAX_FRAMES_PER_SECOND),
            };
            let codec = *codec;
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

    /// The source of capture `serial` ended; returns what that asks of the engine, if it is
    /// still the current capture.
    pub fn source_ended(&mut self, serial: u64, negotiated: bool) -> Option<Steps> {
        let current = self.capture.as_ref()?.serial == serial;
        current.then(|| self.end(ScreenShareEnd::Ended, negotiated, Steps::default()))
    }

    /// Something the share owns failed: a source that worked and then broke was taken away;
    /// anything else could not be sent.
    pub fn failed(&mut self, source: &gst::Object, negotiated: bool) -> Steps {
        let taken_away = self
            .capture
            .as_ref()
            .is_some_and(|open| open.capture.owns(source) && open.capture.flowed());
        let end = if taken_away {
            ScreenShareEnd::Ended
        } else {
            ScreenShareEnd::Failed
        };
        self.end(end, negotiated, Steps::default())
    }

    /// The share ends as `end`: the capture closes, the engine lets go of the source, and
    /// publication stops (offered at once if negotiation allows).
    fn end(&mut self, end: ScreenShareEnd, negotiated: bool, mut steps: Steps) -> Steps {
        crate::diagnostics::screen_share_ended(end, self.request);
        self.capture = None;
        self.source = None;
        self.publication.fail(negotiated, &mut steps);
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

    /// Whether the share or its line has `source` among its elements.
    pub fn owns(&self, source: &gst::Object) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|open| open.capture.owns(source))
            || self.publication.owns(source)
    }

    /// Closes the capture and lets go of the source: the call is ending.
    pub fn release(&mut self) {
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
