# Android final-image boundary proof

This debug-only APK exercises the real JNI and native Surface boundary in the same
`libpapo_sdk_android.so` that contains the generated SDK bindings. It reuses the production Kotlin
adapters and enables the native crate's explicit `integration-proof` feature. Production `:sdk`
builds do not enable that feature and contain neither the loopback servers nor the fixed-frame hook.

The instrumentation first calls the real `NativeVideo.openClient` path: linked GStreamer plugins
initialize, JNI creates native media service ports, and the generated constructor consumes them in
the same image. It shuts that local client down before creating a separate loopback proof profile.

The proof then uses real SDK authentication, gateway signaling, call attempts, generated handles
and production `NativeVideo.bind`. The fixture media port makes membership deterministic. A tiny
test-only JNI operation offers a fixed 16×16 NV12 sample created entirely in Rust to the actual
native mailbox and Surface writer. Android's `ImageReader` supplies the output image for pixel
readback. Decoded pixels never cross UniFFI or the test JNI call.

The case verifies a real frame, replacement of a Surface for the same publisher, a new call attempt,
rejection of a previous attempt's destination, and continuing output after old views detach. It
awaits the unchanged `waitReleased()` observer for every destination before closing its reader.
There is no synthetic drain acknowledgement or separate destination registry.

## Run

Install the repository's Android SDK 37, NDK 30.0.16248370, Rust 1.99.1 Android x86_64 target and
cargo-ndk 4.1.2. Extract the already pinned GStreamer Android 1.28.7 universal distribution and set
`GSTREAMER_ROOT_ANDROID` to its root containing `x86_64/lib/pkgconfig`.

```bash
./android/gradlew -p android :sdk-native-proof:checkSdkNativeProofFormatting \
  :sdk-native-proof:assembleDebug :sdk-native-proof:assembleDebugAndroidTest --console=plain
bash scripts/papo-sdk-native-emulator-test.sh
```

The runner requires the one complete instrumentation case and a newly generated
`sdk-native-proof.json`. Reports are written to the module's build/reports directory. A library
build or export inspection does not satisfy this runtime gate.

This establishes native-services bootstrap, same-image handle conversion, exact-attempt fencing,
real Surface delivery and actual ANativeWindow retirement. It does not establish encoded SFU media
transport, physical microphone/camera capture, Camera2, MediaProjection, audio-focus handling,
foreground services, PiP or the Session 16 production UI lifecycle.
