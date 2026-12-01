//! What this process uses, read from `/proc`: CPU time (all threads and one named thread),
//! resident memory, threads, descriptors, and its DRM clients' GPU memory and engine time
//! (the `drm-*` keys of `fdinfo`, as amdgpu writes them). Linux only.

use std::collections::BTreeMap;

/// Clock ticks per second in `/proc/*/stat` (`USER_HZ`, fixed at 100 on Linux's x86 and ARM ABIs).
const TICKS_PER_SECOND: f64 = 100.0;

/// One reading of the process.
#[derive(Clone, Debug, Default)]
pub(super) struct Usage {
    /// User and system CPU time of every thread, in seconds.
    #[cfg_attr(
        not(feature = "rune-proof"),
        expect(dead_code, reason = "read by the Rune proof")
    )]
    pub cpu_s: f64,
    /// Resident memory in MiB.
    pub rss_mib: u64,
    /// GPU memory the process's DRM clients hold, in MiB.
    pub vram_mib: u64,
    /// GPU busy time per engine (`gfx`, `dec`, `compute`…) summed over the DRM clients, in ns.
    pub engine_ns: BTreeMap<String, u64>,
    #[cfg_attr(
        not(feature = "rune-proof"),
        expect(dead_code, reason = "read by the Rune proof")
    )]
    pub threads: usize,
    #[cfg_attr(
        not(feature = "rune-proof"),
        expect(dead_code, reason = "read by the Rune proof")
    )]
    pub fds: usize,
}

/// Reads the process now; what can't be read stays 0.
pub(super) fn sample() -> Usage {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mut usage = Usage {
        cpu_s: std::fs::read_to_string("/proc/self/stat").map_or(0.0, |stat| cpu_seconds(&stat)),
        rss_mib: kib(&status, "VmRSS:") / 1024,
        threads: count("/proc/self/task"),
        fds: count("/proc/self/fd"),
        ..Usage::default()
    };
    // One DRM client can have several descriptors (libdrm shares a device): count each once.
    let mut clients: BTreeMap<String, String> = BTreeMap::new();
    for entry in std::fs::read_dir("/proc/self/fdinfo")
        .into_iter()
        .flatten()
        .flatten()
    {
        let Ok(info) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        if let Some(client) = info
            .lines()
            .find_map(|line| line.strip_prefix("drm-client-id:"))
        {
            clients.insert(client.trim().to_owned(), info);
        }
    }
    for info in clients.values() {
        usage.vram_mib += kib(info, "drm-memory-vram:") / 1024;
        for line in info.lines() {
            let Some((engine, rest)) = line
                .strip_prefix("drm-engine-")
                .and_then(|line| line.split_once(':'))
            else {
                continue;
            };
            if let Some(ns) = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
            {
                *usage.engine_ns.entry(engine.to_owned()).or_default() += ns;
            }
        }
    }
    usage
}

/// CPU time per thread name (threads sharing a name summed), in seconds. A thread that ended
/// takes its time with it.
#[cfg(feature = "rune-proof")]
pub(super) fn threads_cpu_seconds() -> BTreeMap<String, f64> {
    let mut threads = BTreeMap::new();
    for task in std::fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .flatten()
    {
        let comm = std::fs::read_to_string(task.path().join("comm")).unwrap_or_default();
        let stat = std::fs::read_to_string(task.path().join("stat")).unwrap_or_default();
        *threads.entry(comm.trim().to_owned()).or_insert(0.0) += cpu_seconds(&stat);
    }
    threads
}

/// utime + stime from a `stat` line, in seconds.
fn cpu_seconds(stat: &str) -> f64 {
    let fields: Vec<&str> = stat
        .rfind(')')
        .map_or("", |end| &stat[end + 2..])
        .split_whitespace()
        .collect();
    let ticks = |index: usize| -> f64 {
        fields
            .get(index)
            .and_then(|value| value.parse::<u64>().ok())
            .map_or(0.0, |ticks| ticks as f64)
    };
    (ticks(11) + ticks(12)) / TICKS_PER_SECOND
}

fn kib(text: &str, key: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

fn count(directory: &str) -> usize {
    std::fs::read_dir(directory).map_or(0, Iterator::count)
}
