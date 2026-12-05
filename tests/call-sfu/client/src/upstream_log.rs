//! The fixture's log of upstream microphone packets (`/upstream`), read over loopback HTTP
//! without a client library, and the timings the push-to-talk proof (`ptt_proof.rs`) takes
//! from it: when the first packet of a kind arrived after a moment, how many carried the
//! microphone in a span, and a percentile summary.

use super::Result;
use std::{
    io::{Read, Write},
    time::{SystemTime, UNIX_EPOCH},
};

/// A packet this loud or louder carries the microphone; the closed line sends 127.
const CARRIES: i64 = 100;

/// One upstream packet as the fixture logged it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Packet {
    pub(super) arrived_ns: i64,
    pub(super) seq: u16,
    pub(super) timestamp: u32,
    pub(super) level: i64,
}

impl Packet {
    pub(super) fn carries(&self) -> bool {
        (0..=CARRIES).contains(&self.level)
    }
}

pub(super) fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
        })
}

/// The fixture's upstream log (loopback HTTP, no client library).
pub(super) fn upstream(address: &str) -> Result<Vec<Packet>> {
    let host = address.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = std::net::TcpStream::connect(host)?;
    write!(stream, "GET /upstream HTTP/1.0\r\nHost: {host}\r\n\r\n")?;
    let mut body = String::new();
    stream.read_to_string(&mut body)?;
    let lines = body.split("\r\n\r\n").nth(1).ok_or("no /upstream body")?;
    lines
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let fields: Vec<i64> = line
                .split(' ')
                .map(str::parse)
                .collect::<std::result::Result<_, _>>()?;
            let [arrived_ns, seq, timestamp, level, _bytes] = fields[..] else {
                return Err(format!("bad /upstream line {line:?}").into());
            };
            Ok(Packet {
                arrived_ns,
                seq: u16::try_from(seq)?,
                timestamp: u32::try_from(timestamp)?,
                level,
            })
        })
        .collect()
}

/// Milliseconds from `from_ns` to the first packet after it that `wanted` picks.
pub(super) fn first_after(
    packets: &[Packet],
    from_ns: i64,
    wanted: impl Fn(&Packet) -> bool,
) -> Option<f64> {
    packets
        .iter()
        .find(|packet| packet.arrived_ns >= from_ns && wanted(packet))
        .map(|packet| (packet.arrived_ns - from_ns) as f64 / 1e6)
}

/// Packets carrying the microphone that arrived in `[from_ns, to_ns)`.
pub(super) fn carrying_between(packets: &[Packet], from_ns: i64, to_ns: i64) -> usize {
    packets
        .iter()
        .filter(|packet| packet.arrived_ns >= from_ns && packet.arrived_ns < to_ns)
        .filter(|packet| packet.carries())
        .count()
}

pub(super) fn summary(name: &str, values: &mut [f64]) -> String {
    values.sort_by(f64::total_cmp);
    let at = |share: f64| values[((values.len() - 1) as f64 * share).round() as usize];
    format!(
        "{name}: n={} min {:.1} p50 {:.1} p95 {:.1} max {:.1} ms",
        values.len(),
        values[0],
        at(0.5),
        at(0.95),
        values[values.len() - 1]
    )
}
