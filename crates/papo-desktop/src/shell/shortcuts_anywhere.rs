//! The shell's side of Shortcuts anywhere (`shortcuts_anywhere`): looking for the portal, running
//! the registration on the SDK's runtime (it lives with the app, hidden window and tray
//! included, never with one call), the rows that open the desktop's dialog, and what each
//! shortcut does to the call.
//!
//! A registration starts at launch once the person has set shortcuts anywhere before (the
//! desktop keeps their keys; a desktop that asks before binding asks only then), and otherwise
//! on the first press of a row that opens the desktop's dialog. It ends with the app, or when
//! the desktop closes it; a row's press then starts a new one.

use std::time::{Duration, Instant};

use papo_sdk::InputMode;
use rune::Tx;
use tokio::sync::mpsc;

use super::Shell;
use crate::call::Event;
use crate::global_shortcuts::{self, Shortcut, Signal, Triggers};
use crate::settings::RowId;
use crate::shortcuts_anywhere::{Does, Portal};

/// A bind that took this long went through the person.
const ASKED_AFTER: Duration = Duration::from_secs(2);

/// Window within which a global and a focused delivery of the same call audio shortcut are
/// treated as one physical keypress delivered through both paths (compositors that don't swallow
/// bound global keys from the focused window). Same-origin presses are never suppressed.
const OVERLAP_WINDOW: Duration = Duration::from_millis(150);

/// Which delivery path fired a call audio shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToggleOrigin {
    /// Focused window shortcut (`Ctrl+Shift+M` / `Ctrl+Shift+H`).
    Focused,
    /// `GlobalShortcuts` portal activation.
    Global,
}

/// Which call audio toggle shortcut fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AudioShortcut {
    Microphone,
    Sound,
}

/// What the shell asks of the running registration.
#[derive(Debug)]
pub(crate) enum Ask {
    /// Open the desktop's own dialog (portal v2+).
    Configure,
}

/// What the shell keeps of the running registration.
#[derive(Default)]
pub(crate) struct AnywhereSide {
    /// The registration's state.
    pub(crate) state: crate::shortcuts_anywhere::ShortcutsAnywhere,
    /// The running registration's asks; dropping it closes the session.
    asks: Option<mpsc::UnboundedSender<Ask>>,
    /// The portal was looked for.
    probing: bool,
    /// Last microphone shortcut origin and instant, to deduplicate cross-path overlap.
    last_mic_toggle: Option<(ToggleOrigin, Instant)>,
    /// Last sound shortcut origin and instant, to deduplicate cross-path overlap.
    last_sound_toggle: Option<(ToggleOrigin, Instant)>,
}

/// How the desktop's dialog lists `shortcut`.
fn describe(shortcut: Shortcut) -> String {
    match shortcut {
        Shortcut::PushToTalk => crate::strings::settings_input_push_to_talk(),
        Shortcut::Microphone => crate::strings::settings_shortcut_mic(),
        Shortcut::Sound => crate::strings::settings_shortcut_sound(),
    }
    .to_owned()
}

impl Shell {
    /// Looks for the portal once, with the SDK open; a registration starts if the person set
    /// shortcuts anywhere before.
    pub(super) fn probe_shortcuts_anywhere(&mut self) {
        if self.anywhere.probing {
            return;
        }
        let Some(sdk) = &self.sdk else {
            return;
        };
        self.anywhere.probing = true;
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let present = match zbus::Connection::session().await {
                Ok(connection) => global_shortcuts::available(&connection).await.is_some(),
                Err(error) => {
                    log::info!("no session bus for shortcuts anywhere: {error}");
                    false
                }
            };
            updates.send(move |shell| shell.shortcuts_anywhere_probed(present));
        });
    }

    pub(super) fn shortcuts_anywhere_probed(&mut self, present: bool) -> bool {
        self.anywhere.state.probed(present);
        if present && self.voice_settings().input.shortcuts_set {
            self.start_shortcuts_anywhere(false);
        }
        true
    }

    /// A row that opens the desktop's dialog was pressed: on v2+ portals it opens the dialog on
    /// the running session; on v1 portals (where `BindShortcuts` can only run once per session)
    /// it replaces the session cleanly so the desktop re-opens its binding dialog.
    pub(crate) fn shortcuts_anywhere_row_pressed(&mut self) {
        if self.anywhere.state.portal() != Portal::Present {
            return;
        }
        match &self.anywhere.asks {
            Some(asks) if self.anywhere.state.running() => {
                if self.anywhere.state.configurable() {
                    let _ = asks.send(Ask::Configure);
                } else {
                    self.start_shortcuts_anywhere(false);
                }
            }
            // A registration is starting: the desktop may be asking the person already.
            Some(_) => {}
            None => self.start_shortcuts_anywhere(true),
        }
    }

    /// Keeps `shortcuts_set` truthful: Papo registers at launch iff the desktop currently has at
    /// least one key bound for Papo, so clearing all keys stops unnecessary launch-time binds.
    fn remember_shortcuts_set(&mut self, tx: &mut Tx) {
        let any = Shortcut::ALL
            .into_iter()
            .any(|shortcut| self.anywhere.state.trigger(shortcut).is_some());
        if any != self.voice_settings().input.shortcuts_set {
            let mut next = self.voice_settings().clone();
            next.input.shortcuts_set = any;
            self.set_voice(next, None, tx);
        }
    }

    /// When global push to talk is bound, cancel any active or releasing focused hold so the
    /// two paths never overlap.
    fn sync_global_ptt_ownership(&mut self) {
        if self.push_to_talk_anywhere() {
            self.call_keys.stop_listening();
            self.call_keys_rebound();
        }
    }

    /// Toggles the call's microphone or sound from `origin`, ignoring a duplicate arrival from
    /// the opposite delivery path within `OVERLAP_WINDOW`.
    pub(super) fn call_audio_shortcut(&mut self, action: AudioShortcut, origin: ToggleOrigin) {
        let now = (self.instants)();
        let slot = match action {
            AudioShortcut::Microphone => &mut self.anywhere.last_mic_toggle,
            AudioShortcut::Sound => &mut self.anywhere.last_sound_toggle,
        };
        if let Some((prev_origin, prev_at)) = *slot
            && prev_origin != origin
            && now.saturating_duration_since(prev_at) < OVERLAP_WINDOW
        {
            return;
        }
        *slot = Some((origin, now));
        match action {
            AudioShortcut::Microphone => self.call_mic_pressed(),
            AudioShortcut::Sound => self.call_sound_pressed(),
        }
    }

    /// Starts a registration on the SDK's runtime; `configure` opens the dialog once it runs.
    fn start_shortcuts_anywhere(&mut self, configure: bool) {
        let Some(sdk) = self.sdk.clone() else {
            return;
        };
        let (registration, lost) = self.anywhere.state.starts();
        if let Some(lost) = lost {
            self.call_press(Event::PushToTalk(lost));
        }
        let (asks, mut asked) = mpsc::unbounded_channel();
        // Dropping any prior `asks` closes its session cleanly on its task.
        self.anywhere.asks = Some(asks);
        let updates = sdk.updates();
        sdk.run(move |_client| async move {
            let connection = match zbus::Connection::session().await {
                Ok(connection) => connection,
                Err(error) => {
                    log::warn!("no session bus for shortcuts anywhere: {error}");
                    updates.send(move |shell| shell.shortcuts_anywhere_refused(registration));
                    return;
                }
            };
            let started = Instant::now();
            let registered = global_shortcuts::register(
                &connection,
                crate::window::APP_ID,
                registration,
                describe,
            )
            .await;
            let Ok(mut running) = registered else {
                updates.send(move |shell| shell.shortcuts_anywhere_refused(registration));
                return;
            };
            let triggers = running.triggers().clone();
            let configurable = running.configurable();
            // A desktop that asks the person as it binds (KDE does the first time) has asked
            // already: its dialog opens only after a bind that returned too soon for anyone to
            // have been asked (KDE, 2026-12-02: 4 ms without asking, ~60 s asking).
            let desktop_asked = started.elapsed() >= ASKED_AFTER;
            updates.send_tx(move |shell, tx| {
                shell.shortcuts_anywhere_ready(registration, triggers, configurable, tx)
            });
            if configure && configurable && !desktop_asked {
                running.configure().await;
            }
            loop {
                tokio::select! {
                    signal = running.next() => {
                        let closed = signal == Signal::Closed;
                        updates.send_tx(move |shell, tx| {
                            shell.shortcuts_anywhere_signal(registration, signal, tx)
                        });
                        if closed {
                            return;
                        }
                    }
                    ask = asked.recv() => match ask {
                        Some(Ask::Configure) => {
                            running.configure().await;
                        }
                        None => {
                            running.close().await;
                            return;
                        }
                    },
                }
            }
        });
    }

    pub(super) fn shortcuts_anywhere_ready(
        &mut self,
        registration: u64,
        triggers: Triggers,
        configurable: bool,
        tx: &mut Tx,
    ) -> bool {
        let current = self
            .anywhere
            .state
            .ready(registration, triggers, configurable);
        if current {
            self.sync_global_ptt_ownership();
            self.remember_shortcuts_set(tx);
        }
        current
    }

    fn shortcuts_anywhere_refused(&mut self, registration: u64) -> bool {
        if registration == self.current_registration() {
            self.anywhere.asks = None;
        }
        self.anywhere.state.refused(registration);
        true
    }

    /// What registration `registration` heard from the desktop.
    pub(super) fn shortcuts_anywhere_signal(
        &mut self,
        registration: u64,
        signal: Signal,
        tx: &mut Tx,
    ) -> bool {
        let in_call = self.call.active().is_some();
        let armed = in_call && self.voice_settings().input.input.mode == InputMode::PushToTalk;
        let closed = signal == Signal::Closed;
        let changed = matches!(signal, Signal::Changed(_));
        let does = self
            .anywhere
            .state
            .signal(registration, signal, armed, in_call);
        let current = registration == self.current_registration();
        if closed && current {
            self.anywhere.asks = None;
        }
        if current && changed {
            self.sync_global_ptt_ownership();
            self.remember_shortcuts_set(tx);
        }
        match does {
            Does::Nothing => {}
            Does::PushToTalk(input) => self.call_press(Event::PushToTalk(input)),
            Does::Microphone => {
                self.call_audio_shortcut(AudioShortcut::Microphone, ToggleOrigin::Global);
            }
            Does::Sound => self.call_audio_shortcut(AudioShortcut::Sound, ToggleOrigin::Global),
        }
        true
    }

    fn current_registration(&self) -> u64 {
        self.anywhere.state.registration()
    }

    /// Push to talk's shortcut is lost: the input mode changed.
    pub(super) fn shortcuts_anywhere_lost(&mut self) {
        if let Some(input) = self.anywhere.state.lost() {
            self.call_press(Event::PushToTalk(input));
        }
    }

    /// Whether the desktop's push to talk is bound: Papo's own key then waits.
    pub(super) fn push_to_talk_anywhere(&self) -> bool {
        self.anywhere.state.push_to_talk_bound()
    }

    /// What the Voice and video page shows of Shortcuts anywhere.
    pub(crate) fn shortcuts_anywhere_facts(&self) -> crate::settings::rows::AnywhereFacts {
        let state = &self.anywhere.state;
        crate::settings::rows::AnywhereFacts {
            portal: state.portal(),
            push_to_talk: state.trigger(Shortcut::PushToTalk).map(str::to_owned),
            microphone: state.trigger(Shortcut::Microphone).map(str::to_owned),
            sound: state.trigger(Shortcut::Sound).map(str::to_owned),
        }
    }

    /// A row of the page that opens the desktop's dialog, or Papo's own key row.
    pub(crate) fn settings_key_row_pressed(&mut self, row: RowId) {
        let portal = self.anywhere.state.portal() == Portal::Present;
        match row {
            RowId::PushToTalkKey if !portal => self.push_to_talk_key_row_pressed(),
            RowId::PushToTalkKey | RowId::ShortcutMicrophone | RowId::ShortcutSound => {
                self.shortcuts_anywhere_row_pressed();
            }
            _ => {}
        }
    }
}
