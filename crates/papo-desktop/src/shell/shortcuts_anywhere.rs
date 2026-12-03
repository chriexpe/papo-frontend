//! The shell's side of Shortcuts anywhere (`shortcuts_anywhere`): looking for the portal, running
//! the registration on the SDK's runtime (it lives with the app, hidden window and tray
//! included, never with one call), the rows that open the desktop's dialog, and what each
//! shortcut does to the call.
//!
//! A registration starts at launch once the person has set shortcuts anywhere before (the
//! desktop keeps their keys; a desktop that asks before binding asks only then), and otherwise
//! on the first press of a row that opens the desktop's dialog. It ends with the app, or when
//! the desktop closes it; a row's press then starts a new one.

use papo_sdk::InputMode;
use rune::Tx;
use tokio::sync::mpsc;

use super::Shell;
use crate::call::Event;
use crate::global_shortcuts::{self, Registration, Shortcut, Signal, Triggers};
use crate::settings::RowId;
use crate::shortcuts_anywhere::{Does, Portal};

/// What the shell asks of the running registration.
#[derive(Debug)]
pub(crate) enum Ask {
    /// Open the desktop's own dialog.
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

    /// A row that opens the desktop's dialog was pressed: it opens, once a registration runs.
    pub(crate) fn shortcuts_anywhere_row_pressed(&mut self, tx: &mut Tx) {
        if self.anywhere.state.portal() != Portal::Present {
            return;
        }
        if !self.voice_settings().input.shortcuts_set {
            let mut next = self.voice_settings().clone();
            next.input.shortcuts_set = true;
            self.set_voice(next, None, tx);
        }
        match &self.anywhere.asks {
            Some(asks) if self.anywhere.state.running() => {
                let _ = asks.send(Ask::Configure);
            }
            _ => self.start_shortcuts_anywhere(true),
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
            let registered =
                global_shortcuts::register(&connection, crate::window::APP_ID, describe).await;
            let Ok(mut running) = registered else {
                updates.send(move |shell| shell.shortcuts_anywhere_refused(registration));
                return;
            };
            let triggers = running.triggers().clone();
            // A desktop that asks for the keys as it binds (KDE does the first time, measured
            // 2026-12-02) has asked already: its dialog opens only where it didn't.
            let desktop_asked = !triggers.is_empty();
            updates.send(move |shell| shell.shortcuts_anywhere_ready(registration, triggers));
            if configure && !desktop_asked {
                configure_shortcuts(&mut running, &connection, registration, &updates).await;
            }
            loop {
                tokio::select! {
                    signal = running.next() => {
                        let closed = signal == Signal::Closed;
                        updates.send(move |shell| shell.shortcuts_anywhere_signal(registration, signal));
                        if closed {
                            return;
                        }
                    }
                    ask = asked.recv() => match ask {
                        Some(Ask::Configure) => {
                            configure_shortcuts(&mut running, &connection, registration, &updates)
                                .await;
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
    ) -> bool {
        self.anywhere.state.ready(registration, triggers)
    }

    fn shortcuts_anywhere_refused(&mut self, registration: u64) -> bool {
        self.anywhere.state.refused(registration);
        true
    }

    /// What registration `registration` heard from the desktop.
    pub(super) fn shortcuts_anywhere_signal(&mut self, registration: u64, signal: Signal) -> bool {
        let in_call = self.call.active().is_some();
        let armed = in_call && self.voice_settings().input.input.mode == InputMode::PushToTalk;
        let closed = signal == Signal::Closed;
        let does = self
            .anywhere
            .state
            .signal(registration, signal, armed, in_call);
        if closed && registration == self.current_registration() {
            self.anywhere.asks = None;
        }
        match does {
            Does::Nothing => {}
            Does::PushToTalk(input) => self.call_press(Event::PushToTalk(input)),
            Does::Microphone => self.call_mic_pressed(),
            Does::Sound => self.call_sound_pressed(),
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
    pub(crate) fn settings_key_row_pressed(&mut self, row: RowId, tx: &mut Tx) {
        let portal = self.anywhere.state.portal() == Portal::Present;
        match row {
            RowId::PushToTalkKey if !portal => self.push_to_talk_key_row_pressed(),
            RowId::PushToTalkKey | RowId::ShortcutMicrophone | RowId::ShortcutSound => {
                self.shortcuts_anywhere_row_pressed(tx);
            }
            _ => {}
        }
    }
}

/// Opens the desktop's dialog; a portal without one bound the shortcuts again, whose keys the
/// shell then hears.
async fn configure_shortcuts(
    running: &mut Registration,
    connection: &zbus::Connection,
    registration: u64,
    updates: &crate::sdk_bridge::Updates<Shell>,
) {
    running.configure(connection, describe).await;
    if !running.configurable() {
        let triggers = running.triggers().clone();
        updates.send(move |shell| {
            shell.shortcuts_anywhere_signal(registration, Signal::Changed(triggers))
        });
    }
}
