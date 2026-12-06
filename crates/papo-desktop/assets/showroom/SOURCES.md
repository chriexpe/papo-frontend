# Showroom media

The showroom (`src/showroom/`) shows a sample Papo server as if Papo had been developed inside
it. Its pictures, clip and sound are real artifacts of Papo's own development, made with test
accounts or demo data; the people who post them in the showroom are composites and are not the
project's contributors. Everything here is the project's own work under its licence
(AGPL-3.0-or-later), except where noted.

| File | What it is | When | Made from | Processing |
| --- | --- | --- | --- | --- |
| `egui-android-plugin-inline.jpg` | The egui Android client running a channel plugin inline | 2026-10-16 | `docs/screenshots/app-platforms/android-inline.png` (commit `3aaa4d0`) | Scaled to 1200 px tall |
| `egui-android-plugin-overlay.jpg` | The same plugin full screen on Android | 2026-10-16 | `docs/screenshots/app-platforms/android-overlay.png` (commit `3aaa4d0`) | Scaled to 1200 px tall |
| `windows-opengl-error.jpg` | The first Windows build failing to start (egui needs OpenGL 2.0) | 2026-09-26 | A screenshot of the test machine's console | Cropped to the log; the window title (a local path) cut |
| `egui-windows.jpg` | The egui desktop running on Windows the next day | 2026-09-27 | A screenshot of the test machine | The server's LAN address blurred |
| `egui-call-window.jpg` | An early desktop call in a small window | 2026-09-21 | A screenshot (test accounts) | None |
| `plugin-tinygo.jpg` | A TinyGo plugin's result in a channel | 2026-10-16 | A screenshot (test accounts) | None |
| `plugin-smoke.webm` | The two-client plugin smoke test (an invite to tic-tac-toe) | 2026-10-16 | A screen recording (test accounts) | 10 s from 0:12, cropped to the window, 720 px, VP9, no sound |
| `memory-1-4-gib.jpg` | The system monitor showing the egui client at 1.4 GiB | 2026-10-14 | A screenshot | None |
| `egui-server-card.jpg` | The egui server card with channel notifications | 2026-09-27 | A screenshot (test accounts) | The server's LAN address blurred |
| `egui-appearance.jpg` | The egui Appearance settings with their live preview | 2026-10-10 | A screenshot | None |
| `egui-demo-mode.jpg` | The egui client's demo mode, while bringing it to the Compose client's level | 2026-10-27 | A screenshot | Cropped to the window |
| `rune-spike.jpg` | The first Rune desktop, from the GPUI and Rune comparison | 2026-11 | `docs/rune-spike/rune-dark.png` | Scaled to 1280 px wide |
| `rune-delete-confirm.jpg` | The Rune desktop's delete confirmation | 2026-11-22 | A screenshot (demo data) | None |
| `rune-recording.jpg` | The recording editor reading a 13.8 s Ogg timeline (the recording-timestamps bug) | 2026-12-04 | A screenshot | None |
| `compose-spacing.jpg` | The Compose Android client's Message spacing page | 2026-11-06 | A screenshot | None |
| `compose-call-bar.jpg` | The Compose Android client's call bar | 2026-10-24 | A screenshot (demo server) | None |
| `rune-current.jpg` | The current desktop on `#testing` | 2026-12 | A headless capture of this client's first-run showroom | Cropped to the app |
| `rune-appearance-step.jpg` | The current desktop's first-run Appearance step, light theme, Português (Brasil) | 2026-12 | A headless capture of this client | Scaled to 1200 px wide |
| `desktop-in-motion.webm` | The current desktop switching channels | 2026-12 | 8 s of headless frames of this client's showroom | Cropped to the app, 960 px, VP9, no sound |
| `demo-animation.gif` | The Compose client's demo animation | 2026-10-21 | `android/compose/src/main/assets/demo/animation.gif` | None |
| `sound-check.ogg` | The Compose client's demo tone, as a sound check | 2026-10-21 | `android/compose/src/main/assets/demo/tone.wav` | Ogg Vorbis, quality 2 |

**Composites.** No capture of these moments was kept, so they are put together from the
screenshots of the same period. They show what the conversation says, not a recorded moment.

| File | Shows | Made from | Made how |
| --- | --- | --- | --- |
| `egui-android-keyboard.jpg` | The egui Android build with the keyboard open | `egui-android-plugin-inline.jpg`'s original and a screenshot of the Android keyboard (2026-10-22) | The keyboard's keys only (its suggestions painted out), the chat moved up above it |
| `pip-fixed.jpg` | A call's picture-in-picture showing only the call | `compose-spacing.jpg`'s original and a call screenshot (2026-09-22, test accounts) | One participant tile (no camera picture), floated at the corner |
| `platform-linux.jpg`, `platform-windows.jpg`, `platform-macos.jpg` | One egui window on three systems | `egui-appearance.jpg`'s original | The window cut from the desktop, under a title bar drawn after each system's |

The Android screenshots (and the keyboard composite) show the poster of *Big Buck Bunny* in a link card: © 2008 Blender
Foundation, www.bigbuckbunny.org, licensed under the Creative Commons Attribution 3.0 licence.

The file cards `papo-icons.zip` and `design.md` name real files of the project (the line icon set
and the design notes) by their real sizes; their bytes are not bundled, and a card in the showroom
never saves.
