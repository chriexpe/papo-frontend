//! The shell's side of the first run (`docs/design.md` §7: Appearance, then the server, then the
//! account): starting at Appearance on a device that never saved an account, Continue to the
//! server step and "← Appearance" back, switching the showroom's channel, and finishing for good
//! once an account is saved.
//!
//! The Appearance step's column is a Settings panel on Appearance (`self.settings`), so its rows
//! work and save exactly as in Settings; the step owns it while it shows. The flag and the step
//! are `first_run`'s; the views are `first_run::view`'s.

use papo_sdk::Uuid;
use rune::Tx;

use super::{Shell, Stage};
use crate::first_run::{Room, Step};
use crate::settings::{HeldEvent, SettingsPanel};
use crate::sign_in::{Host, SignIn};

impl Shell {
    /// Where the first run is.
    pub(crate) fn first_run_step(&self) -> Step {
        self.first_run_step
    }

    /// How much of the showroom the window has room for.
    pub(crate) fn first_run_room(&self) -> Room {
        self.first_run_room
    }

    /// The window is `width_pt` wide. Returns whether the showroom's room changed (and with it
    /// which samples show, so their media are asked for again).
    pub(crate) fn first_run_measured(&mut self, width_pt: f32) -> bool {
        let room = Room::of(width_pt);
        if room == self.first_run_room {
            return false;
        }
        self.first_run_room = room;
        self.poll_samples();
        true
    }

    /// The account summary arrived: a device that saved an account has finished the first run
    /// for good; one that never did starts it, at Appearance, unless it is already under way.
    /// Returns whether the step opened (the caller then opens nothing else).
    pub(super) fn first_run_accounts(&mut self, saved: usize) -> bool {
        if saved > 0 {
            self.finish_first_run();
            return false;
        }
        if self.first_run.done() {
            return false;
        }
        match self.first_run_step {
            Step::Off => {
                self.first_run_step = Step::Appearance {
                    channel: crate::showroom::GENERAL,
                };
                self.open_first_run_panel();
                true
            }
            // At Appearance nothing else opens; on the server step its screen stays.
            Step::Appearance { .. } => true,
            Step::Server { .. } => false,
        }
    }

    /// An account is saved: the first run is over for good. Its flag is written by the settings
    /// file's writer; a failed write is tried again at the next account summary.
    fn finish_first_run(&mut self) {
        if self.first_run_step != Step::Off {
            self.first_run_step = Step::Off;
            self.first_run_panel = None;
            if self.settings.is_some() {
                self.close_settings();
            }
        }
        if let Some(write) = self.first_run.finish() {
            self.run_write_untimed(write, |shell, ok| {
                if let Some(next) = shell.first_run.written(ok) {
                    shell.run_write_untimed(next, |shell, ok| {
                        shell.first_run.written(ok);
                    });
                }
            });
        }
    }

    /// The Appearance step's column: a Settings panel on Appearance, owned by the step; the one
    /// set aside by Continue, if any, as it was.
    fn open_first_run_panel(&mut self) {
        let panel = self
            .first_run_panel
            .take()
            .unwrap_or_else(SettingsPanel::new);
        self.settings = Some(panel);
        self.refresh_showroom();
    }

    /// Continue on the Appearance step: the server step opens, the choices kept (each was
    /// saved as it was made).
    pub(crate) fn first_run_continue(&mut self) {
        let Step::Appearance { channel } = self.first_run_step else {
            return;
        };
        // The panel waits for "← Appearance" on its page; a drag still held is dropped, as when
        // Settings closes.
        let mut panel = self.settings.take();
        if let Some(panel) = &mut panel {
            panel.held(HeldEvent::Ended);
        }
        self.close_settings();
        self.first_run_panel = panel;
        self.first_run_step = Step::Server { channel };
        if let Stage::Running { flow: None, .. } = &self.stage {
            let flow = SignIn::new(Host::Window, &mut self.fields);
            self.open_sign_in(flow, None);
        }
    }

    /// "← Appearance" on the server step: back to the step and the showroom as they were. A
    /// server the screens saved without an account is removed, as closing them does.
    pub(crate) fn first_run_back(&mut self, tx: &mut Tx) {
        let Step::Server { channel } = self.first_run_step else {
            return;
        };
        self.close_sign_in();
        self.first_run_step = Step::Appearance { channel };
        self.open_first_run_panel();
        tx.focus(crate::first_run::view::CONTINUE_KEY, true);
    }

    /// A press on a showroom channel: the showroom shows it.
    pub(crate) fn showroom_channel(&mut self, channel: Uuid) {
        if let Step::Appearance { channel: shown } = &mut self.first_run_step {
            *shown = channel;
        }
    }
}
