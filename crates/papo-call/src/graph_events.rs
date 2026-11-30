//! Turns the graph's signals (ICE candidates, transport state, pads, bus errors) into events
//! queued for the engine. What each event means for the call belongs to `engine.rs`.

use crate::{diagnostics, negotiation::connect_ice, pipeline::PadProbe};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_webrtc as rtc;
use papo_sdk::{MediaReportKind, MediaStartError, MediaTransportState};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub(crate) enum Event {
    Report(MediaReportKind),
    PadAdded(gst::Pad, PadProbe),
    PadRemoved(gst::Pad),
    Failure(Option<gst::Object>),
}

/// Queues the graph's signals as events. A full queue cancels `overflow`: the engine fell behind
/// and ends the call rather than lose an event.
pub(crate) fn connect(
    graph: &gst::Pipeline,
    peer: &gst::Element,
    tx: mpsc::Sender<Event>,
    overflow: CancellationToken,
) -> Result<(), MediaStartError> {
    let push = move |event| {
        if let Err(mpsc::error::TrySendError::Full(_)) = tx.try_send(event) {
            overflow.cancel();
        }
    };
    let ice = push.clone();
    connect_ice(peer, move |report| ice(Event::Report(report)));
    let state = push.clone();
    peer.connect_notify(Some("connection-state"), move |peer, _| {
        use rtc::WebRTCPeerConnectionState as S;
        let state_value = match peer.property::<S>("connection-state") {
            S::Connecting => MediaTransportState::Connecting,
            S::Connected => MediaTransportState::Connected,
            S::Disconnected => MediaTransportState::Disconnected,
            S::Failed => MediaTransportState::Failed,
            S::Closed => MediaTransportState::Closed,
            _ => MediaTransportState::New,
        };
        state(Event::Report(MediaReportKind::TransportState(state_value)));
    });
    let added = push.clone();
    peer.connect_pad_added(move |_, pad| {
        if pad.direction() == gst::PadDirection::Src {
            added(Event::PadAdded(pad.clone(), PadProbe::block(pad)));
        }
    });
    let removed = push.clone();
    peer.connect_pad_removed(move |_, pad| {
        if pad.direction() == gst::PadDirection::Src {
            removed(Event::PadRemoved(pad.clone()));
        }
    });
    let bus = graph.bus().ok_or(MediaStartError::Internal)?;
    bus.set_sync_handler(move |_, message| {
        if let gst::MessageView::Error(error) = message.view() {
            diagnostics::graph_error(error);
            push(Event::Failure(message.src().cloned()));
        }
        gst::BusSyncReply::Drop
    });
    Ok(())
}
