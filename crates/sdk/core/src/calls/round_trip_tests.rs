//! The connection's round trip through the coordinator: the engine's measurements reach the
//! call's snapshot only while connected, and go with the connection.

use super::{
    coordinator_tests::{FakeIceFetcher, Harness, id},
    media_port::{MediaReportKind, MediaTransportState},
    model::CallSettings,
};
use crate::ChannelKind;

#[tokio::test(start_paused = true)]
async fn the_round_trip_shows_while_connected_and_goes_with_the_connection() {
    let (me, role, c1) = (id(10), id(20), id(30));
    let h = Harness::new(me, role, vec![(c1, ChannelKind::Voice, false, true)]);
    let call = h
        .join_arriving(c1, CallSettings::default(), FakeIceFetcher::immediate())
        .unwrap();
    let lease = h.media.wait_lease(1).await;
    let round_trip = |ms| MediaReportKind::RoundTrip { round_trip_ms: ms };
    let shown = || call.snapshot().round_trip_ms;

    // Not connected yet: nothing measured to show.
    lease.emit(round_trip(30));
    tokio::task::yield_now().await;
    assert_eq!(shown(), None);

    lease.emit(MediaReportKind::TransportState(
        MediaTransportState::Connected,
    ));
    tokio::task::yield_now().await;
    assert_eq!(shown(), None, "none before the first measurement");
    lease.emit(round_trip(32));
    tokio::task::yield_now().await;
    assert_eq!(shown(), Some(32));
    let version = call.snapshot().version;
    lease.emit(round_trip(32));
    tokio::task::yield_now().await;
    assert_eq!(
        call.snapshot().version,
        version,
        "the same value publishes nothing"
    );

    lease.emit(MediaReportKind::TransportState(
        MediaTransportState::Disconnected,
    ));
    tokio::task::yield_now().await;
    assert_eq!(shown(), None);
    lease.emit(MediaReportKind::TransportState(
        MediaTransportState::Connected,
    ));
    tokio::task::yield_now().await;
    assert_eq!(shown(), None, "a new connection is measured anew");
}
