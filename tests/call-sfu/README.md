# GStreamer SFU proof

The Go fixture runs on loopback. It generates VP8 colour and frame-counter
patterns and 440 Hz and 880 Hz Opus tones. The Rust proof client owns typed
REST and gateway signalling outside the GStreamer engine. Both capture
sources and the speaker output are synthetic.

Requires Go, FFmpeg with libvpx and libopus, Rust, and the GStreamer WebRTC,
Opus and VP8 plugins.

```sh
tests/call-sfu/run.sh
```

In another shell, from the repository root:

```sh
PAPO_CALL_PROOF_ADDRESS=http://127.0.0.1:18765 cargo run --locked -p papo-call-proof
curl -fsS http://127.0.0.1:18765/stats | python3 -c '
import json, sys
stats = json.load(sys.stdin)
assert stats["audio"] > 0 and stats["video"] > 0
print("Upstream RTP verified for audio and camera")
'
```

The proof checks offer layout and RFC 6464, duplex RTP, several cameras and
a distinct screen, PCM tone energy after the audio slot assignment changes, and
the output volume scaling the call's sound (sound off keeps it).
The fixture rejects the first subscription to the replacement camera, then
reuses the old slot, writes a replacement keyframe before publishing the route,
and later writes an old RTP packet with its original assignment extension. The
client checks that the old destination never renders replacement colour. The
media unit test separately exercises exact RTP arrival order without relying
on transport timing.

## Pinned backend

Supply a disposable, empty loopback PostgreSQL database via `DATABASE_URL`
and a policy-compliant generated password via `PAPO_PROOF_PASSWORD`. Use a
fresh database for each codec. The runner verifies the backend checkout against
the SDK's protocol pin.

```sh
python3 scripts/papo-backend-proof.py --backend .papo/backend-voice --media-codec vp8
python3 scripts/papo-backend-proof.py --backend .papo/backend-voice --media-codec h264
```

Add `--credential-continuity` to either codec command to run the negotiated
SDK renewal proof on a fresh database. The SDK publisher keeps its original
call while the observing peer decodes its microphone tone, camera and screen
before, during and after explicit rotation and a second, scheduled rotation.
The test advances only the SDK renewal clock past the deadline chosen by the
actual scheduler. The Go backend token remains unexpired. The test store delays
the rotated secret write so the in-flight interval can be sampled. It checks
that the original microphone and camera elements remain PLAYING through
renewal and reach NULL on native shutdown.

The client checks negotiated WebRTC, duplex PCM, camera publication and
decoding, publisher churn, subscription rejection, reused slot attribution,
and drain. Its diagnostics show the encoder and decoder factory names.

## Native presenters and CPU packing

Use a disposable database as above. The opt-in Rune mode publishes papo-call's
synthetic camera (by default the moving 720p zone plate) and draws the
receiver's decoded frames, and the publisher's mirrored preview, through the
desktop's production presenter (`papo_desktop::call_video`). After a warm-up it
reports frames decoded, pushed and drawn, decoder-to-drawn latency, freezes,
CPU per thread, GPU engine time, memory, threads and descriptors:

```sh
python3 scripts/papo-backend-proof.py \
    --backend .papo/backend-voice --media-codec h264 --rune-proof
```

`PAPO_CALL_PROOF_RUNE_SECONDS` sets the measured span (default 20),
`PAPO_CALL_PROOF_RUNE_WARM_UP` the seconds before it (default 12),
`PAPO_CALL_PROOF_RUNE_REPLACE` how many times the receiver's destination and
presenter are replaced during it (resources are read after each),
`PAPO_CALL_PROOF_RUNE_CAMERA` `synthetic` for the 360p bars, and
`PAPO_CALL_PROOF_RUNE_PLAYBACK` an H.264 Matroska clip decoded in software
beside the call, as a message video is. Close the window to stop early. To
measure without a window, run the proof binary with Rune's `--script` (an end
mark past the run) and `--realtime`.

For isolated CPU packing costs, with no decode or rendering, run
`cargo run --locked -p papo-call --example video_pack_cost -- 720p bgra`.
Profiles are `360p`, `720p`, `1080p` and `four` (four 720p planes per batch);
paths are `nv12` and `bgra`. These measurements exclude rendering and decode.

## Testing the desktop's video by hand

The desktop has no camera of its own in a development build unless asked: build
it with the `synthetic-camera` feature and run it with `PAPO_SYNTHETIC_CAMERA=1`
to use papo-call's synthetic camera (moving bars with a frame number) in calls
and Test camera. Without both, it uses the Camera portal, and a missing camera
is never replaced by a picture.

```sh
PAPO_SYNTHETIC_CAMERA=1 cargo run --locked -p papo-desktop --features synthetic-camera
```

For someone to see, the proof client's peer mode joins a call channel as a
second account with the synthetic 720p zone plate and a 330 Hz tone, receives
every camera the server announces (yours included, as a viewer would), and
leaves on Ctrl+C. A camera nobody receives is suspended within seconds on the
pinned backend: its estimate collapses without a subscriber. Sign the desktop in to the same server as
another account, open the channel, and Join:

```sh
PAPO_CALL_PROOF_ADDRESS=https://papo.example \
PAPO_CALL_PEER=<call channel id> \
PAPO_PEER_USERNAME=<second account> PAPO_PROOF_PASSWORD=<its password> \
    cargo run --locked -p papo-call-proof
```

`PAPO_PEER_CAMERA=off` joins without the camera. Several peers (different
accounts) fill the grid. The server must run the SDK's protocol pin (B-043 for
cameras turned off and on again). Against a disposable local backend
(`target/papo-backend-proof` with `DATABASE_URL` as above, its address in the
file named by `PAPO_PROOF_ADDRESS_FILE`), add `PAPO_PEER_REGISTER=1` to create the
peer's account first; media still reaches the backend over the host's own network
address, as in the Rune proof.

What this covers: the desktop's camera controls, preview, tiles, presenters and
publication against a real SFU, with synthetic sources. It doesn't cover a
physical camera, the Camera portal's dialog or a camera's own buffer pool: those
need a real device.

## Lease pressure and resource counts

```sh
cargo test --locked -p papo-call
cargo test --locked -p papo-call --test lease resources_plateau -- --ignored --nocapture
```

The Linux lease test measures threads and file descriptors after 100 warmed-up
cycles. Run the negotiated variant against the synthetic Go fixture to include
ICE, camera and microphone capture, and repeated leave/rejoin on the same socket.

```sh
PAPO_CALL_PROOF_ADDRESS=http://127.0.0.1:18765 PAPO_CALL_PROOF_PLATEAU=1 \
    cargo run --locked -p papo-call-proof
```

## Audio devices on PipeWire

With the fixture running, the device proof joins on virtual PipeWire devices:
tone sources at distinct levels stand for microphones and null sinks for
speakers, and its own "system default" is virtual too, so no physical
microphone is opened. It checks, from the RFC 6464 level the fixture receives upstream and
the output's PulseAudio device, the input volume's gain, the choice at join, a
microphone and a speaker switch, the fallback when a chosen device is removed mid-call and the return
when it comes back. The call's sound stays off throughout: when a null sink is
removed, PipeWire links the output to the session's default sink until the
engine moves it, and only silence plays there. It needs `pw-cli`
and `gst-launch-1.0` with the PipeWire and PulseAudio plugins, and removes its
`papo-proof-*` nodes on exit.

```sh
PAPO_CALL_PROOF_ADDRESS=http://127.0.0.1:18765 PAPO_CALL_PROOF_DEVICES=1 \
    cargo run --locked -p papo-call-proof
```

Add `PAPO_CALL_PROOF_PLATEAU=1` for 100 negotiated calls on chosen devices,
measuring threads, file descriptors and PipeWire links left after each leave.
The device proofs join with audio processing off, since a steady tone is what
noise suppression removes; the plateau keeps it on.

## Echo cancellation and noise suppression

Start the fixture with a speaking far end (needs `espeak-ng`):

```sh
tests/call-sfu/run.sh -far-speech
```

The echo proof plays the call into a room without devices: the speaker is an
appsink, and what it plays reaches an appsrc microphone 60 ms later at half
amplitude, so nothing is played or captured on the host. From the RFC 6464
level the fixture receives upstream it reports the echo with and without
cancellation from a fresh start, right after an unmute and after a switch to
a speaker farther away (the processor starts fresh), then steady noise and speech over it with and without
noise suppression. It fails if cancellation settles below 20 dB or suppression
below 6 dB.

```sh
PAPO_CALL_PROOF_ADDRESS=http://127.0.0.1:18765 PAPO_CALL_PROOF_ECHO=1 \
    cargo run --locked -p papo-call-proof
```
