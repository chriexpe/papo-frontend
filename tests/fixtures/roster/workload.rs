// Shared by the SDK and SDK UI component benchmarks. Zero iterations runs fixture setup alone
// for process-level allocation controls (libmemusage). Normal runs report component latency.
pub fn size() -> usize {
    std::env::var("PAPO_ROSTER_SIZE").map_or(250, |n| n.parse().unwrap())
}

pub fn measure(mut sample: impl FnMut(usize)) {
    let count = std::env::var("PAPO_ROSTER_SAMPLES").map_or(31, |n| n.parse().unwrap());
    let mut times = Vec::with_capacity(count);
    for n in 0..count {
        let at = std::time::Instant::now();
        sample(n);
        times.push(at.elapsed().as_nanos());
    }
    if !times.is_empty() {
        let first = times[0];
        times.sort_unstable();
        #[expect(
            clippy::print_stderr,
            reason = "manual workload reports its measured latencies"
        )]
        {
            eprintln!(
                "members={} samples={count} first_ns={first} p50_ns={} p95_ns={}",
                size(),
                times[count / 2],
                times[(count * 95).div_ceil(100) - 1]
            );
        }
    }
}
