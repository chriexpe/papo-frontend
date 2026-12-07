# Headless history performance fixtures

Run from the repository root, using the existing target directory:

```sh
mkdir -p target/papo-sdk-7c
cargo run --locked -p papo-sdk-ui --example history_cost -- history 10000 > target/papo-sdk-7c/history-10000.jsonl
cargo run --locked -p papo-sdk-ui --example history_cost -- history 100000 > target/papo-sdk-7c/history-100000.jsonl
cargo run --locked -p papo-sdk-ui --example history_cost -- residency > target/papo-sdk-7c/residency-500.jsonl
cargo run --locked -p papo-sdk-ui --example history_cost -- reconnect > target/papo-sdk-7c/reconnect-100.jsonl
```

These fixtures use a synthetic loopback backend and temporary profiles. They never
use a configured user server. Output contains counts and measurements only.
Linux SDK CI runs all scenarios and uploads their JSON Lines artifacts. Structural
assertions fail the run; durations are advisory and are not CI thresholds.

## Cold account startup

Run `cargo test --locked -p papo-sdk --features test-support --test account_startup -- --nocapture --test-threads=1`.
The two-account cases measure from profile reopen. The ordinary case reports local
open and both accounts reaching Online. The held case delays one previously valid
identity response for up to 30 seconds, reports the other account reaching Online,
then measures shutdown while the delayed response is still held. Each server and
profile is local to the fixture.

## Scenarios and hard assertions

- **History:** hydrate 10k/100k messages, then observe independent live/focused
  windows with a page size of 30. Reaction, append and delete examine exactly one
  publication entry; an edit plus its embed event examines at most two. A reaction
  encodes one payload and writes at most three cache rows, replaces one visible
  item and leaves the disjoint focused window unchanged. Unchanged payload Arcs
  remain shared. Visible reports and paging use the public services.
- **Residency:** three cycles through 500 channels with one active window. Each
  explicit trim satisfies the configured idle count/byte budgets. Raw subscriptions
  and active windows remain usable; reopening restores cache data. This proves an
  idle-model bound, not a bound on every externally retained snapshot.
- **Reconnect:** 100 unread channels each receive 401 disjoint offline arrivals.
  A held REST response permits a 900-event gateway burst to accumulate. Delivery
  handshakes avoid overflowing the fixture's own broadcast buffer. The SDK must
  reach Online without journal overflow, perform at most four history pages per
  channel, upload no read marks, and keep incomplete unread counts as AtLeast.

Small deterministic unit/lifecycle tests additionally cover byte/count eviction,
LRU selection, raw receiver pinning, in-flight ownership, stale generations,
channel removal while evicted and clean regrant. Existing snapshot/diff property
and durable-read/crash tests remain required.

## Report schema, version 1

Each line is one JSON object with `schema_version`, `scenario`, `rows`,
`elapsed_us_advisory`, `diagnostics`, `process_peak_rss_bytes`,
`process_rss_scope`, and `not_measured`.

`diagnostics` is an account-local `HistoryDiagnostics` snapshot:

| Field | Meaning |
| --- | --- |
| pinned_channels / pinned_bytes | Models protected by handles, raw receivers or in-flight references, with estimated retained bytes |
| idle_channels / idle_bytes | Warm models eligible for eviction, with estimated retained bytes |
| work.publication_entries | Cumulative entries inspected for raw publication, including models subsequently evicted |
| work.publication_encodes | Cumulative payload encodings for raw equality checks; a metadata-only update can inspect an entry without encoding it |
| work.publications | Complete accepted raw publications |
| work.persisted_rows / persisted_bytes | Rows and encoded metadata/row bytes submitted to successful cache transactions; not disk sectors, fsync count, SQLite file size or WAL growth |
| work.cache_loads | Cache model hydrations, including reopen after eviction |
| work.evictions | Idle models removed from RAM; disk history remains |
| work.reconnect_journal_peak / reconnect_overflows | Largest queued gateway journal and count of rejected overflowing generations |

Counters are cumulative within one account session, so subtract successive
snapshots to isolate an operation. They contain no resource IDs or payloads.

Idle byte accounting combines encoded entry lengths, publication payload bytes,
and fixed estimates for entry/order indexes, chunks and tombstones. It excludes
allocator overhead, precise persistent-vector node accounting, SDK resource/read
images, old snapshots retained by consumers, media and native rendering. Tombstone
rows restored from disk may conservatively overestimate the retained payload.

`process_peak_rss_bytes` reads Linux VmHWM when available; it is null elsewhere.
It measures the entire fixture process, including the synthetic backend and its
server-side messages, SDK runtime and fixture data. It is not SDK-only memory or
an allocation counter. GPU resources and native rendering are never measured.

## Idle policy and compatibility

`ClientConfig.history` defaults to four idle channels and 32 MiB of accounted
idle history per account. The byte default accommodates roughly two 10k-message
synthetic channels at the observed ~15 MiB estimate each; it is configurable and
is not a universal device recommendation. Zero disables idle retention. Active
capabilities are protected even when their working set exceeds this idle budget.

Maintenance runs after reading consumes accepted snapshots, on history changes,
and once per second. `Session::trim_history()` provides an explicit deterministic
maintenance point, including for memory-pressure handling. Inspection through
`history_diagnostics()` does not hydrate cold channels or trigger eviction.
Closing the last handle can therefore retain an idle model until maintenance.

Raw `HistorySnapshot.messages` now uses the already-locked imbl persistent Vector.
Consumers retain iteration/indexing but should use `front()` / `push_back()` and
persistent slicing rather than Vec-specific APIs. All raw deliveries remain full
coherent Reset snapshots; version/generation and sticky closure rules are unchanged.
Keeping old snapshots is a consumer-owned cost, with unchanged nodes shared.
Rehydrated publications reserve versions above the account's prior high-water mark,
so old same-generation snapshot stamps cannot alias a recreated model. Normal
updates within a resident channel remain consecutive.

A versioned local observation is checked in as `history-performance-baseline.json`.
It records source/provenance and structural work before/after, not timing thresholds.
The baseline counter adapter omits publication bytes from its memory estimate, so
those estimates are deliberately not compared. Whole-process RSS has its own scope.

The retention tradeoff is explicit: the 500-channel baseline keeps 499 idle models
warm; the candidate keeps four. Repeated cycles consequently perform more SQLite
hydrations. This bounds idle memory rather than promising free warm revisits.
Reopening a Timeline can additionally revalidate the restored stale coverage.

## Comparing results

Record source revision, Rust version, Cargo profile overrides, platform/hardware,
scenario size, whether other builds were running, and fixture/report version.
Compare the same workload and instrumentation. Separate hydration from steady
mutation costs, encoded estimates from process RSS, and SDK work from rendering.
A single wall-clock sample does not establish p50/p95 or justify a timing budget.
The checked structural budgets are the stable regression gates.

The 900-event reconnect case leaves headroom under the 1024-entry journal. Bursts
exceeding capacity still deliberately reject their generation and reconcile again;
this fixture does not claim infinite traffic tolerance or authorize dropping events.

## Physical disk budget (Session 11)

The same harness also accepts `disk 10000` and `disk 100000`. Both run in Linux
CI and emit a physical report followed by the existing history diagnostics.
They hydrate one channel, explicitly trim to 2 MiB, and require actual allocated
files to fit that ceiling, bounded history transactions (at most 80 changed
rows), retained messages, and an explicit older-history gap. The small ceiling
is a fixture setting, not a production default. Microsecond cursors and equal
creation timestamps use the existing 7c seed convention.

`physical` includes `budget_bytes`, `allocated_bytes`, `database_bytes`
(main SQLite plus WAL/SHM/journal), `media_bytes`, protected `outgoing_bytes`, profile lock/security-marker `profile_bytes`,
`reclaimed_bytes`, `media_evictions`, `history_turns`,
`max_history_rows_per_turn`, `reclaim_blocked` and `pressure`. Allocation uses
filesystem allocated-size APIs, not SQLite row sizes or logical file lengths.
Content-addressed files count once. Directory entries, exported client files,
OS credentials and process memory are outside this file-allocation report.
`staging_bytes` is the subset of outgoing allocation used by active copies,
oversized editable originals and export scratch. Up to `staging_budget_bytes`
(2 GiB by default) is charged to a separate allowance. Ordinary published
sendable blobs remain charged to the cache budget. The total physical ceiling
is the sum of the two budgets. Maintenance remeasures after reclamation.

Before eviction, maintenance checkpoints WALs and incrementally vacuums already
free cache pages in 64-page turns. It then retires global LRU media refs/files,
followed by 20-message oldest prefixes in least recently opened channels across
accounts. It measures affected database allocation between bounded turns and
rescans the profile every 64 eviction turns and at the end. A held reader stops
further deletion in that cache and reports blocked reclamation; a later trim
reclaims already free pages even when there are no remaining message victims.
The durable state/outgoing floor and 24-hour orphan recovery grace can prevent
meeting a tiny ceiling; `pressure` remains true in that case.

`media-performance-baseline.json` records local observations, source context and
advisory durations. These establish deterministic physical/row gates, not p95
latency, SDK-only RSS, real-device performance or a complete process-memory cap.
Unit/integration regressions additionally cover allocated WAL/SHM accounting,
reader-blocked recovery, account-removal fences, cold retention, pinned entries,
tombstones and exact pagination after eviction.


## Concurrent encoded cache hits

`cargo run --locked -p papo-sdk --features test-support --example media_cost`
measures eight rounds of four warm 16 MiB objects across two accounts, sequentially
and concurrently. Both modes include reference validation, file reading, SHA-256
and LRU work; network population precedes measurement. JSON contains counts and
advisory durations only. This fixture does not measure native decoding or assert
a latency threshold.

The recorded local comparison in `media-performance-baseline.json` observed
sequential/concurrent totals of 308/308 ms before and 302/160 ms after narrowing
read exclusion. These are individual warm-cache observations, not p95 evidence.
Two read slots bound admitted read allocations; digest pins protect files while
reading outside global exclusion. Deterministic tests prove that a held read
allows another account's hit, survives eviction/collection, and cannot deliver
after its reference is retired. Queued stale denial callbacks cannot revoke a
new-generation grant. Under-budget orphan cleanup and resumable 100-entry turns
are separately checked, including explicit collection starting a full pass.

## Resident unresolved read-mark maintenance (AUD-14, V1)

Measured on 2026-12-07 with Linux 7.3.7-2-cachyos, AMD Ryzen 9 7900X and
rustc 1.99.1, release profile (thin LTO, one codegen unit), CPU 8. The fixture
in `bb62321e` drives the SDK's whole history-change reading refresh for one
channel with an unresolved mark outside its held rows. It uses the normal
canonical publication and the session reading store. Each size gets five warmup
refreshes and 51 timed batches (1,000, 20 and 2 refreshes per batch).
Three rounds rotated the order of three release binaries. Each cell shows
median-of-rounds p50 / p95 of per-refresh batch means, in microseconds.

| Held messages | Audit 31000cfc | Canonical lookup db7f3764 | Publication lookup b57c83c5 |
| ---: | ---: | ---: | ---: |
| 200 | 13.300 / 25.843 | 4.210 / 4.811 | 0.476 / 2.134 |
| 10,000 | 2,440.489 / 5,647.815 | 224.870 / 269.054 | 0.469 / 0.536 |
| 100,000 | 31,148.883 / 50,302.217 | 16,282.495 / 29,543.260 | 0.485 / 0.586 |

Median of the three mean scheduled thread CPU times, from
`/proc/thread-self/schedstat`, in microseconds per refresh:

| Held messages | Audit | Canonical lookup | Publication lookup |
| ---: | ---: | ---: | ---: |
| 200 | 11.842 | 4.140 | 0.476 |
| 10,000 | 1,883.202 | 231.163 | 0.516 |
| 100,000 | 28,603.271 | 15,751.240 | 0.918 |

For each revision use the same test-only fixture (`bb62321e` can be
cherry-picked onto the audit control), build with
`cargo test --locked --release -p papo-sdk --lib --features test-support --no-run`,
then execute the reported test binary:

```sh
taskset -c 8 "$test_binary" repeated_unresolved_read_mark_maintenance --ignored --nocapture --test-threads=1
```

The indexed path reuses the publication's existing UUID-to-payload mapping.
The unknown-mark result also makes the preliminary exact-count traversal
redundant. A failed publication falls back to the last accepted snapshot.
These timings cover local scheduled maintenance with one representative
200-row window and two stress sizes. The missing-mark branch performs no
network request or durable write. A separate 151-message loopback test pages
in the missing mark with equal timestamps and verifies its durable SQLite
point. UI delivery, allocation volume, and storage latency were not measured.

## Unread badge replies on resident history (AUD-14 #3, V1)

On 2026-12-07, `badges::recount::evaluate` ran against one real SDK session
with a published complete channel and SQLite read evidence. Both revisions
used the same test fixture and exact expected mention count. The control is
`f3ca4efa`, which already includes the independent read-mark changes above.
The corrected revision is `6f2e0452`.

The mixed conversation has 100 unread messages, of which 13 reply to four
recent parents. The recent stress case has 100 replies to the four oldest
parents. The broad cases make half the channel unread, with each unread
message replying either to one of four old parents or to a different parent.
Each parent is an account-authored person and each reply is foreign. Separate
regressions cover webhook and bridged identities, unavailable parents, a
quarantined channel, and a newer publication replacing the observed one.

Each cell shows p50 / p95 wall-clock milliseconds, or mean scheduled CPU
milliseconds for the caller thread. Values are medians of four rounds. The
release binaries alternated order on CPU 8 of a Ryzen 9 7900X, Linux
7.3.7-2-cachyos, rustc 1.99.1 (thin LTO, one codegen unit). Each workload
had three warmups and 31 individually timed recounts per round. Other builds
ran on this host. Wall time includes the SQLite query. Caller CPU excludes
work on separate SQLite threads.

| Held | Unread workload | Control p50 / p95 | Corrected p50 / p95 | Control CPU | Corrected CPU |
| ---: | --- | ---: | ---: | ---: | ---: |
| 200 | Mixed | 0.251 / 0.315 | 0.246 / 0.341 | 0.036 | 0.027 |
| 200 | Recent, four parents | 0.260 / 0.382 | 0.243 / 0.333 | 0.043 | 0.028 |
| 200 | Half unread, four parents | 0.259 / 0.357 | 0.248 / 0.304 | 0.044 | 0.032 |
| 200 | Half unread, distinct parents | 0.260 / 0.358 | 0.259 / 0.346 | 0.048 | 0.043 |
| 10,000 | Mixed | 1.259 / 2.420 | 0.258 / 0.297 | 1.100 | 0.028 |
| 10,000 | Recent, four parents | 0.799 / 1.784 | 0.250 / 0.313 | 0.719 | 0.034 |
| 10,000 | Half unread, four parents | 4.649 / 5.634 | 1.440 / 2.431 | 4.135 | 1.263 |
| 10,000 | Half unread, distinct parents | 5.348 / 6.109 | 3.762 / 4.191 | 4.893 | 3.368 |
| 100,000 | Mixed | 23.484 / 25.011 | 0.240 / 0.303 | 22.875 | 0.029 |
| 100,000 | Recent, four parents | 19.494 / 21.655 | 0.257 / 0.423 | 18.939 | 0.036 |
| 100,000 | Half unread, four parents | 55.431 / 61.707 | 31.415 / 34.187 | 53.658 | 30.743 |
| 100,000 | Half unread, distinct parents | 63.238 / 73.112 | 46.511 / 50.824 | 63.136 | 44.680 |

At 200 rows the wall times largely overlap and mixed p95 rose by 0.026 ms.
Larger histories benefit from starting iteration at the read boundary, using
existing published payload keys for sparse parent sets, and sharing the
accepted key sequence for one dense scan outside the publication lock. No
additional retained index is allocated. This fixture measures a changed
channel's recount. It does not drive UI delivery or measure allocator traffic.

Build and run the fixture at each revision:

```sh
cargo test --locked --release -p papo-sdk --lib --features test-support --no-run
taskset -c 8 "$test_binary" unread_reply_parent_cost --ignored --nocapture --test-threads=1
```
