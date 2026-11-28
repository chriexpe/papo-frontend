# Linux Desktop Memory Profiling & Reproducer Toolkit

Standalone C/Python/Rust reproducers and `LD_PRELOAD` profiling tools from the Linux anonymous memory investigation (PR #270 and the follow-up media/GIF memory pass).

## Tools

| File | Purpose |
| --- | --- |
| `mem_probe.c` | Lightweight `LD_PRELOAD` snapshotter (`MEM_PROBE_DIR`, `MEM_PROBE_INTERVAL`, `MEM_PROBE_ON_EXIT`, `SIGUSR1`, `SIGUSR2` trim) capturing `/proc/<pid>/smaps`, `smaps_rollup`, `status`, thread names, and glibc `malloc_info(0, ...)`. |
| `alloc_tracker.c` | `LD_PRELOAD` native C/C++/Rust `malloc`/`calloc`/`realloc`/`free`/`posix_memalign`/`aligned_alloc`/`mmap`/`munmap`/`madvise` stack-trace profiler using `libunwind` (`ALLOC_TRACE_DIR`, `ALLOC_TRACE_MIN_SIZE`, `SIGUSR1` dump). |
| `smaps_analyzer.py` | Parses `smaps` + `malloc_info.xml` snapshots into RSS, PSS, Anonymous RSS, `[heap]`, 64 MiB secondary glibc arenas, direct `mmap` chunks, free bins, and live in-use bytes. |
| `symbolize_tracker.py` | Symbolizes `alloc_tracker.so` trace dumps with `addr2line` + `/proc/<pid>/maps`. |
| `synth_arena_repro.c` | Minimal pure-C reproducer demonstrating glibc secondary-arena retention and `M_MMAP_THRESHOLD` dynamic-bump behavior across short-lived thread pools. |
| `gst_probe_repro.c` | Minimal GStreamer probe/teardown reproducer demonstrating arena growth across repeated `decodebin` pipelines and mitigation via `M_ARENA_MAX=4`, locked `M_MMAP_THRESHOLD=128 KiB`, and `malloc_trim(0)`. |
| `gst_bench.c` | Multi-threaded GStreamer decode throughput & RSS/HWM benchmark for comparing glibc tuning and alternative allocators. |
| `contention_bench.c` | Multi-threaded small/medium allocation contention microbenchmark (`M_ARENA_MAX=4` vs glibc default). |
| `gif_bench.rs` | Standalone GIF frame-by-frame decode, display-sized downsampling, and CPU% benchmark against local GIF fixtures. |

## Quick Build & Usage

```bash
# Build LD_PRELOAD probes
cc -O2 -shared -fPIC scripts/memory-profiling/mem_probe.c -o /tmp/mem_probe.so -ldl -lpthread
cc -O2 -shared -fPIC scripts/memory-profiling/alloc_tracker.c -o /tmp/alloc_tracker.so -ldl -lpthread -lunwind

# Build standalone C reproducers / benchmarks
cc -O2 scripts/memory-profiling/synth_arena_repro.c -o /tmp/synth_arena_repro -lpthread
cc -O2 scripts/memory-profiling/contention_bench.c -o /tmp/contention_bench -lpthread
cc -O2 scripts/memory-profiling/gst_probe_repro.c $(pkg-config --cflags --libs gstreamer-1.0 gstreamer-app-1.0) -o /tmp/gst_probe_repro -lpthread
cc -O2 scripts/memory-profiling/gst_bench.c $(pkg-config --cflags --libs gstreamer-1.0 gstreamer-app-1.0) -o /tmp/gst_bench -lpthread

# Profile a release build (with debug symbols for Rust + C/C++ stack attribution)
CARGO_PROFILE_RELEASE_DEBUG=1 CARGO_PROFILE_RELEASE_STRIP=false \
  cargo build --release -p papo-desktop --features rune/tooling

# Time-series RSS / smaps / malloc_info snapshots
LD_PRELOAD=/tmp/mem_probe.so MEM_PROBE_DIR=/tmp/probe_out MEM_PROBE_INTERVAL=2 MEM_PROBE_ON_EXIT=1 \
  ./target/release/papo-desktop --realtime --at 44.0 --size 1280x800 --scale 1 --script /tmp/script.json

python3 scripts/memory-profiling/smaps_analyzer.py /tmp/probe_out/pid*_010_tick.smaps.txt /tmp/probe_out/pid*_010_tick.malloc_info.xml

# Live native allocation stack attribution (send SIGUSR1 while running to dump)
LD_PRELOAD=/tmp/alloc_tracker.so ALLOC_TRACE_DIR=/tmp/trace_out ALLOC_TRACE_MIN_SIZE=4096 \
  ./target/release/papo-desktop ...
kill -USR1 <pid>
python3 scripts/memory-profiling/symbolize_tracker.py /tmp/trace_out/pid<pid>_000_usr1 30
```
