//! One video publication of the call (the camera, or a shared screen): its send line, whether
//! frames reach the line's encoder, whether the server has been offered it and announces it, and
//! whether the network suspended it. Shared by `camera.rs` and `screen.rs`; what feeds the line
//! (a camera's capture, a shared screen) is theirs, behind [`Feed`].
//!
//! - **The line** is made the first time the publication sends and kept for the rest of the
//!   call. It starts `inactive` and becomes `sendonly` only in the offer that first publishes it,
//!   and stays so: an offer made for another reason before the line's first frame (no `a=ssrc`
//!   yet) never carries it as sending, and the server classifies a new sending line as camera or
//!   screen only from what each offer says it publishes (`MediaReportKind::LocalOffer`), so one
//!   offer introduces at most one new line ([`Host::may_introduce`]). Turning publication off
//!   detaches the feed and turning it on attaches it again, each told by an offer; neither changes
//!   the line's direction, which would make the server's peer stop its receiver, nor adds an
//!   m-line.
//! - **Publishing** offers only once the encoder's first frame is out (a watch on its output,
//!   `send_line.rs`), so the offer carries the line's SSRC.
//! - **Confirmation** (`publication/confirmation.rs`): received once the server announces it.
//! - **Congestion** (`publication/congestion.rs`): the send-rate owner's target applied, and
//!   suspension (the feed detached, no offer) once announced.

mod confirmation;
mod congestion;

pub(crate) use confirmation::CONFIRM_TIMEOUT;

use crate::{
    graph_events::{Event, EventQueue},
    negotiation::Codec,
    pipeline::MediaResult,
    platform::MediaDevices,
    send_line::{LineStart, SendLine},
    video_encoder::VideoEncoder,
};
use gstreamer as gst;
use gstreamer_app as app;
use papo_sdk::MediaReportKind;
use std::cell::Cell;

/// What hands a publication's frames to its line: attached while it sends, detached while it
/// doesn't. Neither touches the source itself.
pub(crate) trait Feed {
    /// Frames go to the line now.
    fn feeding(&self) -> bool;
    /// Starts handing frames to `input`; nothing if already feeding.
    fn feed(&mut self, graph: &gst::Pipeline, input: &app::AppSrc) -> MediaResult<()>;
    /// Stops handing frames to the line, once none is on its way.
    async fn starve(&mut self);
    /// What the source puts out, which the line's input takes; `None` for a source whose caps
    /// come with each frame (its size changes).
    fn caps(&self) -> Option<gst::Caps>;
}

/// The room's encoder for a publication.
pub(crate) enum Encoder {
    /// The room's codec isn't known yet.
    NotYet,
    Chosen {
        codec: Codec,
        encoder: VideoEncoder,
    },
    /// No encoder for the room's codec here: the publication can't be sent in this call.
    Missing,
}

impl Encoder {
    /// The encoder for `codec` on this host, or `Missing`.
    pub fn choose(codec: Codec) -> Self {
        match VideoEncoder::choose(codec) {
            Ok(encoder) => Encoder::Chosen { codec, encoder },
            Err(_) => Encoder::Missing,
        }
    }
}

/// Where a publication opens and the graph it opens in.
pub(crate) struct Host<'a> {
    pub graph: &'a gst::Pipeline,
    pub peer: &'a gst::Element,
    pub devices: &'a dyn MediaDevices,
    /// Negotiation allows an offer now (an answer isn't awaited).
    pub negotiated: bool,
    /// The offer this reconcile may make can still introduce a new line. One offer introduces at
    /// most one: with two new sending lines and both intents on, the server can't tell the camera
    /// from the screen.
    pub introduction: Cell<bool>,
    /// Recently signalled RFC 3550 CSRC assignment IDs on this PeerConnection; newly created
    /// video senders pick a local SSRC outside this bounded window on a best-effort basis.
    pub avoid_ssrcs: &'a [u32],
}

impl Host<'_> {
    /// Takes this offer's one introduction, if nobody took it yet.
    pub fn may_introduce(&self) -> bool {
        self.introduction.replace(false)
    }
}

/// What keeping a publication in step asks of the engine.
#[derive(Default)]
pub(crate) struct Steps {
    pub reports: Vec<MediaReportKind>,
    /// Publication started or stopped: the engine offers anew.
    pub offer: bool,
}

/// Why a publication can't send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineFailed;

pub(crate) struct Publication {
    line: Option<SendLine>,
    /// Numbers each attach of the feed to the line, so a late first frame is ignored.
    watch: u64,
    /// The encoder put out a frame from the feed attached under `watch`.
    flowing: bool,
    /// Where the line's watch says the first frame came, and as what.
    events: EventQueue,
    flowing_event: fn(u64) -> Event,
    stalled_event: fn(u64) -> Event,
    /// The last offer went with this published: a change needs a new offer.
    published: bool,
    congestion: congestion::Congestion,
    /// Whether the server announces it.
    confirmation: confirmation::Confirmation,
}

impl Publication {
    /// A publication whose first frames are told to `events` as `flowing_event(watch)` and whose
    /// first-frame timeouts are told as `stalled_event(watch)`.
    pub fn new(
        events: EventQueue,
        flowing_event: fn(u64) -> Event,
        stalled_event: fn(u64) -> Event,
    ) -> Self {
        Self {
            line: None,
            watch: 0,
            flowing: false,
            events,
            flowing_event,
            stalled_event,
            published: false,
            congestion: congestion::Congestion::default(),
            confirmation: confirmation::Confirmation::default(),
        }
    }

    /// The last offer published it.
    pub fn published(&self) -> bool {
        self.published
    }

    /// Sends `feed` on the line, making the line the first time; only once negotiation allows an
    /// offer. The offer waits for the encoder's first frame ([`Self::frames_flowing`]) and, for a
    /// line no offer has published yet, for this offer's one introduction. `start` is how a new
    /// line sends until the send-rate owner says otherwise.
    pub fn publish(
        &mut self,
        host: &Host<'_>,
        encoder: (Codec, &VideoEncoder),
        start: LineStart,
        feed: &mut impl Feed,
        steps: &mut Steps,
    ) -> Result<(), LineFailed> {
        let line = match &mut self.line {
            Some(line) => {
                line.rebuild_if_broken(host.graph, encoder.1, feed.caps().as_ref())
                    .map_err(|_| LineFailed)?;
                if let Some((size, frames_per_second, bitrate_bps)) = self.congestion.target {
                    line.retarget(size, frames_per_second, bitrate_bps);
                }
                line
            }
            empty => {
                let mut line = SendLine::new(
                    host.graph,
                    host.peer,
                    encoder.0,
                    encoder.1,
                    feed.caps().as_ref(),
                    start,
                    host.avoid_ssrcs,
                )
                .map_err(|_| LineFailed)?;
                // A line made again (after a failure) sends what the owner last asked.
                if let Some((size, frames_per_second, bitrate_bps)) = self.congestion.target {
                    line.retarget(size, frames_per_second, bitrate_bps);
                }
                empty.insert(line)
            }
        };
        if !feed.feeding() {
            if let Some(caps) = feed.caps() {
                line.take(&caps);
            }
            let input = line.input().ok_or(LineFailed)?.clone();
            feed.feed(host.graph, &input).map_err(|_| LineFailed)?;
            if self.published {
                // Back after a pause for bandwidth: receivers need a picture to start from.
                line.keyframe();
            }
            // The source or encoder can fail after accepting Playing.
            self.watch += 1;
            self.flowing = false;
            let watch = self.watch;
            let (events, flowing) = (self.events.clone(), self.flowing_event);
            let (stalled_events, stalled) = (self.events.clone(), self.stalled_event);
            line.expect_frames(
                move || {
                    events.push(flowing(watch));
                },
                move || {
                    stalled_events.push(stalled(watch));
                },
            );
        }
        if self.flowing && !self.published {
            if !line.introduced() {
                if !host.may_introduce() {
                    // Another line is introduced by this offer: this one goes in the next.
                    return Ok(());
                }
                line.introduce();
            }
            self.published = true;
            steps.offer = true;
        }
        Ok(())
    }

    /// Detaches `feed` from the line; the server hears of it once an offer is allowed.
    pub async fn stop(
        &mut self,
        feed: Option<&mut impl Feed>,
        negotiated: bool,
        steps: &mut Steps,
    ) {
        if let Some(feed) = feed {
            feed.starve().await;
        }
        if let Some(line) = self.line.as_mut() {
            line.stop_expecting();
        }
        self.flowing = false;
        // A suspension was for the publication that stopped; the next one starts sending.
        self.congestion.suspended = false;
        if negotiated && std::mem::take(&mut self.published) {
            self.confirmation.forget();
            steps.offer = true;
        }
    }

    /// Detaches `feed` for the network, not the person: no offer, and the server still has it.
    pub async fn pause(&mut self, feed: Option<&mut impl Feed>) {
        if let Some(feed) = feed {
            feed.starve().await;
        }
        if let Some(line) = self.line.as_mut() {
            line.stop_expecting();
        }
    }

    /// The feed or the line failed: nothing waits for frames, and publication stops (offered at
    /// once if negotiation allows; else at the next reconcile, which stops it).
    pub fn fail(&mut self, negotiated: bool, steps: &mut Steps) {
        if let Some(line) = self.line.as_mut() {
            line.stop_expecting();
        }
        self.flowing = false;
        self.congestion.suspended = false;
        // Waiting for an answer, the line stops at the next reconcile instead, and the server
        // still has the publication: what it said of it holds until then.
        if negotiated && std::mem::take(&mut self.published) {
            self.confirmation.forget();
            steps.offer = true;
        } else {
            self.confirmation.stop_waiting();
        }
    }

    /// Tears down the failed encoding chain (and the RTP tail only if `tail_failed`, preserving
    /// the negotiated transceiver and payloader continuity otherwise) and stops publication.
    pub fn fail_line(&mut self, tail_failed: bool, negotiated: bool, steps: &mut Steps) {
        if let Some(line) = self.line.as_mut() {
            line.mark_broken(tail_failed);
        }
        self.fail(negotiated, steps);
    }

    /// The line's watch saw the first frame of the feed attached under `watch`; returns whether
    /// that is still the current one (and `wanted`), so the publication is reconciled (offered).
    pub fn frames_flowing(&mut self, watch: u64, wanted: bool) -> bool {
        let current = watch == self.watch && wanted;
        if current {
            self.flowing = true;
        }
        current
    }

    /// Whether a first-frame timeout for `watch` still belongs to the active unflowed attach.
    pub fn first_frame_timed_out(&self, watch: u64, wanted: bool) -> bool {
        watch == self.watch && wanted && !self.flowing
    }

    /// Whether `source` is this line's encoder element.
    pub fn owns_encoder(&self, source: &gst::Object) -> bool {
        self.line
            .as_ref()
            .is_some_and(|line| line.owns_encoder(source))
    }

    /// Whether `source` belongs to this line's persistent RTP packetizer tail.
    pub fn owns_tail(&self, source: &gst::Object) -> bool {
        self.line
            .as_ref()
            .is_some_and(|line| line.owns_tail(source))
    }

    /// Whether this line still has automatic in-line encoder recovery budget.
    pub fn can_recover_encoder(&self) -> bool {
        self.line
            .as_ref()
            .is_some_and(SendLine::can_recover_encoder)
    }

    /// Rebuilds the line's encoding chain in place with `new_encoder` while keeping the
    /// negotiated transceiver, codec, and feed intent intact.
    pub async fn recover_encoder(
        &mut self,
        graph: &gst::Pipeline,
        new_encoder: &VideoEncoder,
        mut feed: Option<&mut impl Feed>,
    ) -> Result<(), LineFailed> {
        let was_feeding = feed.as_ref().is_some_and(|feed| feed.feeding());
        if let Some(feed) = feed.as_deref_mut() {
            feed.starve().await;
        }
        let raw = feed.as_ref().and_then(|feed| feed.caps());
        let Some(line) = self.line.as_mut() else {
            return Err(LineFailed);
        };
        if !line.can_recover_encoder() {
            return Err(LineFailed);
        }
        line.recover_encoder(graph, new_encoder, raw.as_ref())
            .map_err(|_| LineFailed)?;
        if was_feeding && let Some(feed) = feed {
            if let Some(caps) = raw {
                line.take(&caps);
            }
            let input = line.input().ok_or(LineFailed)?.clone();
            feed.feed(graph, &input).map_err(|_| LineFailed)?;
            self.watch += 1;
            self.flowing = false;
            let watch = self.watch;
            let (events, flowing) = (self.events.clone(), self.flowing_event);
            let (stalled_events, stalled) = (self.events.clone(), self.stalled_event);
            line.expect_frames(
                move || {
                    events.push(flowing(watch));
                },
                move || {
                    stalled_events.push(stalled(watch));
                },
            );
        }
        Ok(())
    }

    /// Whether the line has `source` among its elements.
    pub fn owns(&self, source: &gst::Object) -> bool {
        self.line.as_ref().is_some_and(|line| line.owns(source))
    }
}
