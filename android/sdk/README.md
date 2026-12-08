# Android SDK consumption boundary

This Android library contains generated production SDK bindings, a Keystore credential adapter,
native editor/list adapters and the narrow JNI host bridge. The production Compose application does
not depend on it yet. Session 16 chooses navigation, Android permissions, lifecycle ownership and UI.

The behavioral owners are the current SDK and SDK UI. The parked Android client is not a reference
for shared behavior. This module has no token renewal coordinator, permission evaluator, message
store, read algorithm, outbox, delivery ledger, or second attachment cache.

## Build and generated code

The project uses the Android SDK, NDK, minimum API and Rust versions pinned in the repository. The
module defaults to `arm64-v8a,x86_64`; `-PpapoSdkAbis=arm64-v8a` selects one supported ABI.

`scripts/papo-sdk-android.sh` builds the `crates/sdk/android-native` host and generates Kotlin
from its exact final `libpapo_sdk_android.so`. That single image links the SDK, FFI and `papo-call`.
It preserves Rust type and factory identity across generated bindings and JNI; an independently
linked `libpapo_ffi.so` must not be packaged beside it as another SDK owner. The headless FFI crate
itself does not depend on GStreamer or `papo-call`.

The production native build requires the project's GStreamer Android SDK at
`GSTREAMER_ROOT_ANDROID`, with the `arm64` and/or `x86_64` distributions matching the selected ABIs.
The script checks the NDK compiler and GStreamer pkg-config inputs. It does not download an unpinned
native SDK or silently substitute an unavailable platform backend.

```bash
./android/gradlew -p android :sdk:assembleDebug :sdk:assembleRelease \
  :sdk:lintDebug :sdk:testDebugUnitTest -PpapoSdkAbis=arm64-v8a,x86_64 --console=plain
```

UniFFI 0.32.2 emits immutable records in `com.papo.sdk.generated`. `SecretBytes` is a custom type
whose ordinary formatting is redacted. Generated source and native libraries belong in the module's
build directories. Library naming is inferred from the library supplied to the generator, so the
proof APK and final production host each load their own matching image.

## Client and account readiness

`NativeVideo.openClient(context, config)` initializes the native host off the main thread, constructs
one opaque `FfiNativeServices` object in the final image, and passes it to
`FfiClient.openWithNative`. Construction injects the actual media/recording ports directly; there is
no global factory registry. The temporary native-services wrapper is then closed.

Client construction establishes local profile readiness. Observe `client.accountAuth(account)` or
await `client.waitForSession(account)` for the particular account required by the screen. One
restoring or unavailable account must not prevent another account from becoming usable. `Online`
does not mean that every history page, unread count or read upload is current.

Before opening a timeline, subscribe to `session.observeCapabilities(channelId)` on the retained
session. `FfiTimelineException.History` preserves `Unverified` and `AccessUnknown`; keep that unknown
state and await a subsequent publication before a UI retry. This shared capability stream wakes on
resource or connection changes even when its projected values are equal, matching Desktop's
original-session resource/connection watch. A capability value is an affordance, not an admission
grant: the timeline operation still decides whether it can open. Closure or retirement ends that
owner's pending opening. Do not replace its session or retry unrelated errors. History diagnostic
counters are measurements; the proof APK's initial catch-up barrier uses them only to establish a
deterministic test scenario, not to coordinate production readiness.

Retain the exact returned session for a screen's lifetime. An old session or call handle cannot be
replaced by a fresh lookup inside an adapter. On navigation/account replacement, cancel and join the
old collection, release its active capabilities, then establish the new owner.

`AndroidSdkClient.shutdown()` runs the blocking SDK shutdown fence on the IO dispatcher and then
waits for actual completion of the credential worker. Its report describes storage/read shutdown.
Native destination and device completion remain observable through their own SDK handles; a
storage deadline is not evidence that a native device or foreign platform operation has stopped.

## Observation and native UI state

`sdkObservation` consumes generated `snapshot()/next()/cancel()` objects with Kotlin coroutines.
Initial state and the source stream are registered atomically by Rust. There is no Rust-owned UI
callback and no dedicated operating-system thread per listener. Kotlin retains at most one pending
delivery; subsequent lag stays in the existing bounded SDK stream and its Reset behavior.

`collectWhileActive(owner)` applies events on `Dispatchers.Main.immediate` within
`repeatOnLifecycle`. Ending that owner cancels and joins its collection before a new lifecycle run
starts. A blocked Kotlin listener cannot block an SDK socket, storage writer or runtime thread. If
the listener itself does not cooperate with Kotlin cancellation, its own coroutine cannot be
claimed drained until its code actually returns.

`ChannelState`, `MemberGroupState`, `ServerListState`, `TimelineState` and `OutgoingState` apply
ordered edits in one Compose mutable snapshot. Unchanged list rows keep their Kotlin identities.
Timeline content and its opaque reading stamp are committed together. Reading overlays are
observed separately from content rows. Native scroll anchors remain item identities, rather than
indices reconstructed from a refreshed list.

Each State belongs to its original client/session/window and must be created afresh when that owner
changes. Capture the concrete State in the collector; an old collector must never look up a mutable
"current State". Call `close()` on the main dispatcher when its UI owner retires. Close clears the
projection and makes later `apply` calls no-ops; it does not replace cancellation/joining of the
original collector or release of the SDK capability. Exposed row lists are read-only views.

`OutgoingState` uses `observeChanges()`. Progress-only publications carry no unchanged operation
payloads. SDK UI compares immutable SDK operation identities and encodes list edits through the
same shared list-diff algorithm used by other projections. The original full-snapshot observer is
available for explicit snapshot consumers; list UIs should use incremental delivery.

Operation rows in both the outbox and timeline expose attachment metadata without retaining staging
or preparation pins. An explicit `outgoing.captureAttachment(localId, index)` acquires an independent
SDK attachment capability for an editor or preview. Acquire it before the operation is retired and
release its owned handle when that use ends. Draft and composer capture results deliberately retain
their SDK pins; immutable list delivery can therefore be discarded without keeping a native staging
operation alive.

Only report messages that the resumed, uncovered UI actually exposed, using the exact timeline
stamp applied with those rows. `reportVisible` rejects another window's stamp and stale publication
evidence. Selecting a channel, receiving a cached row or applying a Reset never implies a read.

Generated `close()` releases a wrapper reference. First call the capability's explicit `cancel()`,
`release()` or stop operation when it owns ongoing work. Immutable message/content/stamp objects
may remain referenced by UI snapshots or in-flight reports; do not destroy them while those owners
still use them. Actively owned subscriptions, windows, streams and native destinations must be
retired explicitly.

## Credentials and uncertain outcomes

`AndroidSecretStore` encrypts private no-backup entries with an Android Keystore AES-GCM key.
Authenticated entry identity includes canonical server identity, user identity and the exact SDK
credential generation. There is no insecure fallback or replacement of a missing encryption key
while encrypted entries remain.

One bounded worker serializes platform work. Cancellation can remove a request that has not started;
an executing OS mutation runs to completion. Later reads are ordered after that actual mutation,
not merely after cancellation of its waiter. An exclusive profile file lock remains held until the
worker terminates. It also fences older bridge instances and processes. Published writes use checked
file synchronization, atomic replacement and directory synchronization.

The SDK remains the authority for cancellation, deadline, Uncertain, renewal and generation changes.
The adapter returns `settled = true` only after its ordered fence; it does not invent a token recovery
state. A canceled/timed-out write may still complete. A fenced read-back is required before the SDK
can rely on absence or a subsequent mutation. Platform exceptions are translated into sanitized
typed failures and secret record formatting stays redacted.

## Composer and content admission

`ComposerEditor` holds an immutable native editor value, including whatever text, cursor, IME and
selection state the UI needs. Capture autosaves before debounce. Every edit/send receives a native
sequence; the SDK `ComposerDraft` owns durable ordering and revision checks.

`captureAndClear` synchronously captures original SDK attachment pins before clearing the visible
editor and produces a one-shot submission ticket
with an immutable local operation ID. `admit` performs the SDK's atomic composer-to-outbox transfer.
It restores the submitted editor only when the shared SDK explicitly reports `NotAdmitted`, and
only if no newer native edit has occurred. The required `restore` callback retains native
text/selection/IME facts and attaches fresh SDK payload handles, because disposed UI tiles may have
released their old wrappers. It never saves the visible empty state separately. Autosave captures
likewise pin their original SDK sources synchronously; close a capture abandoned during debounce.

Cancellation and `Reconcile` do not prove failed admission. Retain the ticket and inspect that exact
local operation ID through the SDK outbox before deciding what to show. Do not automatically restore
or submit again. After successful admission, Failed/Unknown and explicit duplicate-risk retry belong
to the outbox, rather than the old composer submission.

An uncertain/canceled ticket retains its original SDK attachment pins until the caller reconciles
and explicitly closes it. A definite rejection that preserves newer typing likewise keeps its
recovery ticket. `snapshot()` returns fresh owned payload handles to combine with `original` native
editor facts after that decision. Successful admission or successful automatic restoration closes
the ticket; a bare cancellation never discards the only captured payload.

The restoration mapper adopts the fresh payload's owned sources into the returned immutable editor
value. Release unused or abandoned snapshot sources with `releaseAttachmentSources()`. If that
mapper fails before returning a value, the adapter releases its unadopted fresh wrappers and leaves
the original ticket available for explicit recovery.

`stageContent` opens a granted `content://` source with `ContentResolver`, reads on the IO dispatcher
and admits chunks of at most 64 KiB to SDK staging. It does not create another Android staging file.
The native input has a bounded two-chunk queue; finish is explicit successful EOF and cancellation
is a source failure. A provider that ignores thread interruption can delay actual descriptor
closure. Pending/staged handles preserve their SDK account ownership and pins.

Encoded media uses bounded reads or the native stream/file capability. Decode and frame delivery
stay native. `NativeVideo.bind` creates a destination for the exact call attempt and Surface. Detach
calls `release()` and awaits `waitReleased()` before closing the wrapper. It does not unbind a newer
destination that replaced the same publisher's old view.

## Proofs and acceptance scope

The `:sdk-proof` APK compiles the same production Kotlin adapters against generated FFI with the
explicit `integration-proof` feature. Its local fixture servers return real protocol data to the
real SDK. Tests cover typed credentials, actual Keystore persistence, account restoration and
replacement, production timeline diffs/Reset/stamps, composer ordering, blocked/failing collectors,
bounded encoded streams and a real ContentProvider source.

The proof's extra server runtime, fixture controls and ContentProvider are excluded from the
production native image. Its native factory is a test port; the proof does not establish the final
GStreamer/JNI platform integration.

```bash
./android/gradlew -p android :sdk:checkSdkFormatting :sdk-proof:checkSdkProofFormatting \
  :sdk-proof:testDebugUnitTest :sdk-proof:assembleDebug :sdk-proof:assembleDebugAndroidTest
bash scripts/papo-sdk-emulator-test.sh
```

The runner requires all selected instrumentation cases and two newly generated measurement reports.
It removes stale reports before running. `sdk-boundary-metrics.json` contains actual elapsed times,
projection row counts, encoded payload bytes and sampled process/JVM/native heap/thread counts.
Workloads include large snapshots, incremental timeline/member/channel changes, independent reading
overlays, repeated account observations, SDK call controls through the fixture media port, and
bounded encoded streaming/staging. Call measurements do not claim physical media latency.

`sdk-lifecycle-metrics.json` records observer retirement separately: two warmup batches and six
measured batches each create, cancel and close 32 sets of four generated observers. It samples
process/JVM thread counts, JVM/native heap use and process PSS after retirement, reporting sampled
extrema and trends across the six measured batches. These observations include allocator retention;
the workload uses no forced garbage collection and establishes neither peak allocation nor a
long-duration leak bound. The same case exercises actual `LifecycleRegistry` start/stop/restart,
checks that the previous collector joins before a new baseline, and verifies that a closed state
ignores a late delivery. SDK shutdown must complete with an admitted request held by the fixture
and an application listener still blocked. The report distinguishes that SDK completion from the
later release and joining of the listener's own code.

Both reports identify their measurement limits. Empty discovery, incomplete reports and failed
ownership assertions fail the gate. Timings and resource trends are recorded for review without
invented device-independent latency or allocator-return thresholds. The execution ledger records
which source revision passed each gate; authored workload code alone is not measurement evidence.

### Final native image

Completed CI evidence includes debug/release production builds and ELF/AAR inspection for both
supported ABIs, plus strict native-package Clippy for both ABIs. The dedicated
[:sdk-native-proof APK](../sdk-native-proof/README.md) has also executed on an Android API 35
x86_64 emulator. Its package contains one final `libpapo_sdk_android.so`; the production AARs
exclude the proof fixture and fixed-frame hook.

That runtime case exercises native-services bootstrap, generated/JNI handle conversion, a real
Surface's pixel readback, replacement and exact-call-attempt fencing, and actual native window
retirement. It uses loopback signaling, a fixture media port and a fixed Rust-generated frame.
Arm64 was built and inspected; that Surface execution was x86_64. Build/package/runtime evidence
and the subsequent scoped lint result have distinct source revisions, recorded in the execution
ledger rather than combined into an unqualified green run.

Physical microphone and camera ownership, encoded call transport, MediaProjection permission and
lifecycle behavior, and prolonged resource/power measurements remain platform acceptance work.
Production Compose migration, foreground service/PiP integration and activation of SDK push belong
to their approved later scope. The R5 gate still applies before production SDK push is enabled.
