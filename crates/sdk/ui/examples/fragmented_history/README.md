# Fragmented history under physical disk pressure

This fixture exercises H-05 and H-08 through the public SDK, a loopback HTTP/WebSocket server and the native SQLite cache. The workload compares the audited frontend `31000cfc` with resource reconciliation `5e8920dc`. It also compares separated windows with a contiguous control that holds the same number of messages.

## Workload

Linux 7.3.7 x86-64, Ryzen 9 7900X, 4 KiB XFS, Rust 1.99.1, workspace dev optimization (level 1, dependencies level 3), no incremental/debug symbols. Three fresh processes per revision, size and layout. Runs were sequential with revision order reversed for the second trial. Concurrent host builds add scheduling noise. Peak RSS includes the SDK, synthetic server and SQLite.

Each profile has one channel, seven IDs per equal-timestamp group, a 2 MiB physical disk ceiling and an open history handle. The 10k seed uses 40 cursor windows and the 100k seed uses 160. Each page loads 100 older messages, with a 100-row live page already held. The separated strides are 250 and 625 messages. The contiguous stride is 100. Each fourth window receives an isolated deletion. Then 31 completed reaction events change one retained message. Explicit maintenance runs against actual allocated pages. After disconnect, 12 messages arrive without a gateway and the first reconnect history page waits 75 ms. Eight original windows and the newest page are probed after overlap.

The fixture opens the account cache read-only. It checks exact equality of SQLite message IDs with the union of the held messages and tombstones before pressure, after reclamation and after reconnect. It checks every adjacent known row against coverage, including excluded gaps and the evicted prefix. The observation connection closes before maintenance.

## Results

Times are milliseconds. Each timing and RSS value is the median of three runs. The reaction columns give the median of the within-run p50 and p95 of 31 samples. Usable requires Online, the new suffix and the new generation’s pin list.

| Seed / layout | Revision | Load | Reaction p50 / p95 | Trim | Online / usable | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 10,000 / contiguous | frozen | 211 | 0.23 / 0.29 | 399 | 124.2 / 124.2 | 47.8 |
| 10,000 / contiguous | corrected | 272 | 0.24 / 2.07 | 404 | 7.0 / 119.8 | 47.8 |
| 10,000 / fragmented | frozen | 341 | 0.40 / 1.52 | 296 | 118.8 / 118.8 | 47.6 |
| 10,000 / fragmented | corrected | 243 | 0.39 / 0.48 | 453 | 9.8 / 125.7 | 47.9 |
| 100,000 / contiguous | frozen | 1550 | 0.26 / 0.45 | 3052 | 130.8 / 130.8 | 181.8 |
| 100,000 / contiguous | corrected | 1846 | 0.28 / 1.99 | 3334 | 8.3 / 132.7 | 181.9 |
| 100,000 / fragmented | frozen | 2009 | 3.28 / 6.20 | 4494 | 134.8 / 134.8 | 183.3 |
| 100,000 / fragmented | corrected | 2099 | 2.09 / 3.14 | 4062 | 10.7 / 139.0 | 183.0 |

These deterministic counts were identical on both revisions. Page rows in the table include the initial 100-row live page. SQLite message rows after trim include the durable tombstones. Each accepted reaction submitted two data rows and examined one publication entry. The physical writer separately stores channel metadata.

| Seed / layout | Loaded rows / chunks | Retained rows / SQLite message rows | Chunks / gaps after trim | Reconnect rows | Trim turns / max rows per turn | Sample hits after trim | Total persisted rows / publication entries |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 / contiguous | 4,100 / 1 | 1,890 / 1,900 | 1 / 1 | 1,902 | 110 / 43 | 4/8 | 9,047 / 6,569 |
| 10,000 / fragmented | 4,100 / 40 | 1,875 / 1,885 | 18 / 35 | 1,887 | 111 / 45 | 4/8 | 9,122 / 6,584 |
| 100,000 / contiguous | 16,100 / 1 | 1,840 / 1,880 | 1 / 1 | 1,852 | 711 / 43 | 1/8 | 34,531 / 30,619 |
| 100,000 / fragmented | 16,100 / 160 | 1,815 / 1,855 | 18 / 35 | 1,827 | 714 / 45 | 1/8 | 34,730 / 30,644 |

All 24 runs reached the physical limit, preserved every tombstone (10 or 40) and kept all unfetched intervals incomplete. The sparse 100k history retained 17 internal unknown intervals plus its unknown oldest prefix. The 35 published gaps mark the affected run boundaries. Before trimming, all eight sampled windows were served from cache. After reconnect the fresh newest page served 16 cached rows. Eight historical probes requested revalidation and served the expected 128 rows in each layout. Reconnect itself made one history and one pin request, with a journal peak of one and zero overflows.

## Where the time went

Fragmentation already raises single-entry mutation and trim costs on the audited code. On corrected 100k profiles, 160 runs versus one raises reaction p50 from 0.28 to 2.09 ms and trim from 3.33 to 4.06 s. On the audited code the same comparison is 0.26 to 3.28 ms and 3.05 to 4.49 s. T3 reduces time to Online; a single selected history still waits for the intentionally delayed page. Its usable time is similar across revisions, with host noise larger than the observed differences in this case.

An additional three paired 100k runs timed individual functions on a disposable copy of the corrected tree. For each reaction, rebuilding the persisted structural layout took 403 µs median with 160 runs vs 27 µs with one. Building the public chunks and gaps took 112 vs 1.4 µs. During pressure, the 714 fragmented trim turns rebuilt the structural layout 2,142 times, for 631 ms total, compared with 2,133 builds and 77 ms in the contiguous control. Building the public chunks and gaps across those turns used 179 ms vs 5 ms. The probes include elapsed time in the named sections; SQLite queue, checkpoint, scheduling and other costs are separate. These probe timings are separate from the main table.

The smallest follow-up worth testing is to reuse the already-committed structural layout during a prefix eviction and pass the newly computed one to persistence. Today each turn computes its old layout, its new layout, then computes the new layout again inside `State::persist`. A candidate must preserve physical deletion, old-layout recovery, tombstones, exact gap publication, and the 80-row transaction bound. This evidence supports testing that local reuse before adding an index or global coverage cache.

## Reproduce

Build with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -p papo-sdk-ui --example fragmented_history`. Run `target/debug/examples/fragmented_history 10000 fragmented`, then repeat for `100000` and for `contiguous` at each size. Copy this example and its sibling `fragmented_history/` directory into a clean audited checkout for the control. The existing `history_cost/fixture.rs` helpers are identical on the two revisions. Each invocation emits JSON Lines, including aggregate work counters and measured allocation/reclamation.
