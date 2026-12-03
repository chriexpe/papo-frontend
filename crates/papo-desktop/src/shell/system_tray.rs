//! The system tray from the shell's side (`docs/design.md` §8, D9
//! additions; §6): whether closing hides the window to the tray, what a
//! click or a menu pick on the tray's icon does, and showing the window
//! again when the tray goes away while it is hidden, so Papo is never a
//! process nobody can reach.
//!
//! The window hides to the tray only while a tray host shows the icon and
//! Close to tray is on; a call goes on (§17.8). Quit always quits, through
//! the exit fence (asking first while in a call or while an upload runs, in
//! a window it shows for that). In a call the menu leads with the call's
//! items and the tooltip says so (`call_quit`).

use rune::{AppHandle, Tray, TrayEvent, Tx};

use super::{Presence, Shell};
use crate::badges::Badge;
use crate::quit_ask::Leaving;
use crate::system_tray::{Asked, TrayCall, asked, icon, menu, tooltip};
use crate::tray_icon::Mark;

/// The tray as the shell holds it.
#[derive(Default)]
pub(crate) struct TrayState {
    icon: Icon,
    /// Whether a tray host shows the icon now (`lifecycle::tray_host`);
    /// none until the watch first answers.
    host: Option<bool>,
    /// The menu as it was set: whether it offers Hide Papo (the window shows), and the call
    /// its items act on.
    menu: Option<(bool, Option<TrayCall>)>,
    /// The badge the icon carries now, and whether the tooltip says a call.
    mark: Option<(Mark, bool)>,
}

/// Papo's tray icon.
#[derive(Default)]
enum Icon {
    /// Being made, off the main thread.
    #[default]
    Making,
    /// Made. A headless test has none to hold, only says one exists.
    Made(Option<Tray>),
    /// None could be made: the platform has no tray, or the icon failed.
    Missing,
}

impl TrayState {
    /// The icon to change, when one was made.
    fn tray(&self) -> Option<&Tray> {
        match &self.icon {
            Icon::Made(tray) => tray.as_ref(),
            Icon::Making | Icon::Missing => None,
        }
    }
}

impl Shell {
    /// Takes the tray's icon, once made (`lib::run`).
    pub(crate) fn adopt_tray(&mut self, tray: Option<Tray>, app: &AppHandle<Shell>) {
        self.tray.icon = match tray {
            Some(tray) => Icon::Made(Some(tray)),
            None => Icon::Missing,
        };
        self.tray.menu = None;
        self.tray.mark = None;
        self.sync_tray_menu();
        self.sync_tray_badge();
        self.keep_window_reachable(app);
    }

    /// Keeps the icon's badge and tooltip in step with what every account
    /// has unread (mentions and direct messages counted, else a dot), while
    /// Tray counter is on, and the tooltip with a call under way. The icon
    /// is set only when its badge changes.
    pub(crate) fn sync_tray_badge(&mut self) {
        let Some(tray) = self.tray.tray() else {
            return;
        };
        let mark = if self.general.settings().tray_counter {
            Mark::of(Badge::sum(
                self.nav.servers().account_badges.values().copied(),
            ))
        } else {
            Mark::Nothing
        };
        let in_call = self.call.active().is_some();
        let before = self.tray.mark.as_ref();
        if before.is_some_and(|(shown, call)| *shown == mark && *call == in_call) {
            return;
        }
        if before.is_none_or(|(shown, _)| *shown != mark)
            && let Some(icon) = icon(&mark)
            && let Err(error) = tray.set_icon(icon)
        {
            log::warn!("the tray icon was not changed: {error}");
        }
        tray.set_tooltip(tooltip(&mark, in_call));
        self.tray.mark = Some((mark, in_call));
    }

    /// Whether closing the window hides it to the tray now.
    pub(crate) fn hides_to_tray(&self) -> bool {
        self.tray_shown() && self.general.settings().close_to_tray
    }

    /// Whether a tray host shows the icon now.
    pub(crate) fn tray_shown(&self) -> bool {
        self.tray.host == Some(true) && matches!(self.tray.icon, Icon::Made(_))
    }

    /// Opens the window when nothing could open it otherwise.
    fn keep_window_reachable(&self, app: &AppHandle<Shell>) {
        if self.window_unreachable() {
            app.open();
        }
    }

    /// The window is closed and no tray can show the icon (none could be
    /// made, or no host shows it), so Papo would be a process nobody can
    /// reach. Until both are known, it is not.
    pub(crate) fn window_unreachable(&self) -> bool {
        let no_icon = matches!(self.tray.icon, Icon::Missing);
        let no_host = self.tray.host == Some(false);
        self.window.presence == Presence::Closed && (no_icon || no_host)
    }

    /// Papo started hidden (at login, with Start in the tray on): the
    /// window is closed until the tray's icon opens it, or until no tray
    /// can show it.
    pub(crate) fn started_hidden(&mut self) {
        self.window_left();
    }

    /// The language changed: the tooltip and the menu are written again.
    pub(crate) fn tray_language_changed(&mut self) {
        self.tray.mark = None;
        self.tray.menu = None;
        self.sync_tray_menu();
        self.sync_tray_badge();
    }

    /// A tray that shows an icon, without making one: what headless tests
    /// hide to.
    #[cfg(test)]
    pub(crate) fn fake_tray(&mut self, host: bool) {
        self.fake_tray_facts(Some(true), Some(host));
    }

    /// What a headless test says of the tray: whether an icon was made
    /// (none: still being made), and what the host watch answered (none:
    /// not yet).
    #[cfg(test)]
    pub(crate) fn fake_tray_facts(&mut self, made: Option<bool>, host: Option<bool>) {
        self.tray.icon = match made {
            None => Icon::Making,
            Some(true) => Icon::Made(None),
            Some(false) => Icon::Missing,
        };
        self.tray.host = host;
    }

    /// The tray host came or went. One that goes while the window is hidden
    /// brings the window back. Returns whether the view changed (Close to
    /// tray's row says why it can't be on).
    pub(crate) fn tray_host_changed(&mut self, present: bool, app: &AppHandle<Shell>) -> bool {
        log::debug!("a tray host shows the icon: {present}");
        self.tray.host = Some(present);
        self.keep_window_reachable(app);
        true
    }

    /// A click on the tray's icon or a pick in its menu.
    pub(crate) fn tray_event(
        &mut self,
        event: &TrayEvent,
        app: &AppHandle<Shell>,
        tx: &mut Tx,
    ) -> bool {
        match asked(event) {
            Asked::Toggle(token) => {
                if self.window.shown() && self.window.focused {
                    self.hide_to_tray(tx);
                } else {
                    show(app, token);
                }
            }
            Asked::Open => show(app, None),
            Asked::Hide => self.hide_to_tray(tx),
            Asked::Quit => {
                self.leave_or_ask(Leaving::Quit, tx);
                // The question needs a window in front to be asked in.
                let asking = self.leaving.is_some() || self.leaving_call.is_some();
                if asking && !(self.window.shown() && self.window.focused) {
                    show(app, None);
                }
            }
            Asked::CallMic(attempt) => match self.tray_menu_call(attempt) {
                Some(call) => self.tray_call_mic(&call),
                None => return false,
            },
            Asked::CallLeave(attempt) => match self.tray_menu_call(attempt) {
                Some(call) => self.tray_call_leave(&call),
                None => return false,
            },
            Asked::Nothing => return false,
        }
        true
    }

    /// The call the tray's menu was set for, if it was set for `attempt`.
    fn tray_menu_call(&self, attempt: papo_sdk::CallAttemptId) -> Option<TrayCall> {
        self.tray
            .menu
            .as_ref()
            .and_then(|(_, call)| call.clone())
            .filter(|call| call.attempt == attempt)
    }

    /// Hides the window to the tray, while one shows the icon; the app and
    /// its accounts go on.
    pub(crate) fn hide_to_tray(&mut self, tx: &mut Tx) {
        if self.tray_shown() {
            tx.close_window();
        }
    }

    /// The window closed while the app runs on: it is off screen, and the
    /// shown timeline keeps its place, since the window that comes back
    /// draws a new viewport (Wayland makes a new one).
    pub(crate) fn window_left(&mut self) {
        self.window.presence = Presence::Closed;
        // Nobody sees the meter or the preview: the microphone and the camera close, and no
        // video is received.
        self.stop_microphone_test();
        self.stop_camera_test();
        self.follow_call_videos();
        if let Some(open) = self.tabs.shown_mut() {
            open.hide();
        }
        self.sync_tray_menu();
        self.call_left_to_tray();
    }

    /// The window is back after closing (`on_ready` of the window Wayland
    /// made anew, or shown again elsewhere): the shown timeline returns to
    /// its place.
    pub(crate) fn window_back(&mut self, tx: &mut Tx) -> bool {
        if self.window.presence != Presence::Closed {
            return false;
        }
        self.window.presence = Presence::Shown;
        if let Some(open) = self.tabs.shown_mut() {
            open.shown_again();
        }
        self.call_step(crate::call::Event::Tick, tx);
        self.follow_call_videos();
        self.sync_tray_menu();
        true
    }

    /// Keeps the tray menu in step with the window (Open Papo, Hide Papo)
    /// and the call (its items, its microphone).
    pub(crate) fn sync_tray_menu(&mut self) {
        let now = (self.window.shown(), self.tray_call());
        if self.tray.menu.as_ref() == Some(&now) {
            return;
        }
        if let Some(tray) = self.tray.tray() {
            tray.set_menu(menu(now.0, now.1.as_ref()));
            self.tray.menu = Some(now);
        }
    }

    /// The call changed: the tray's menu and tooltip follow it.
    pub(super) fn tray_follows_call(&mut self) {
        self.sync_tray_menu();
        self.sync_tray_badge();
    }
}

/// Shows and focuses the window, with the tray host's activation token when
/// it gave one.
fn show(app: &AppHandle<Shell>, token: Option<String>) {
    match token {
        Some(token) => app.activate(token),
        None => app.open(),
    }
}
