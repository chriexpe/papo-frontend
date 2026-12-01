//! A call while the window goes (`docs/design.md` §17.8): the names "Leave the call and quit?"
//! says, the system notification the first time on this device that the window closes to the
//! tray during a call ("Papo is still in the call"; the device counts as told once it showed),
//! and the tray's call items: "In {channel} · {server}", Turn off (on) microphone and Leave call,
//! each acting only on the attempt its menu was made for (the id carries it), through the
//! fenced control path.
//!
//! The call itself goes on with the window closed: it is the SDK's, never the window's. Owns
//! these; the questions are `quit_ask`'s, the tray's menu and icon `system_tray`'s.

use super::Shell;
use crate::call::Event;
use crate::system_tray::TrayCall;

/// The id of the first-close notification: one, replaced if it is ever posted again.
const TRAY_NOTICE_ID: &str = "papo-call-tray";

impl Shell {
    /// The call's channel and server, by name ("Call" for a channel no longer listed); empty
    /// without a call.
    pub(crate) fn call_place_names(&self) -> (&str, &str) {
        let Some(active) = self.call.active() else {
            return ("", "");
        };
        let (channel, server) = self.call_names(active.account, active.channel);
        if channel.is_empty() {
            (crate::strings::call_unnamed(), server)
        } else {
            (channel, server)
        }
    }

    /// The window closed to the tray: the first time on this device that a call goes on
    /// without it, a system notification says so. The device counts as told once it showed.
    pub(super) fn call_left_to_tray(&mut self) {
        let quitting = self.window.quitting || rune::quitting();
        if quitting
            || !self.hides_to_tray()
            || self.call.active().is_none()
            || self.call_tray_notice.told()
        {
            return;
        }
        let (channel, _) = self.call_place_names();
        let notification =
            rune_notify::Notification::new(TRAY_NOTICE_ID, crate::strings::call_tray_title())
                .body(crate::strings::call_tray_body(channel));
        let Some(sdk) = &self.sdk else {
            return;
        };
        let updates = sdk.updates();
        // Posting waits on the session bus: never on the UI thread.
        sdk.run(move |_client| async move {
            let posted =
                tokio::task::spawn_blocking(move || rune_notify::post(&notification)).await;
            if matches!(posted, Ok(true)) {
                updates.send_tx(|shell, tx| {
                    shell.call_tray_told(tx);
                    false
                });
            } else {
                log::debug!("the call's tray notification was not shown");
            }
        });
    }

    /// The notification showed: the device is told, for good.
    pub(super) fn call_tray_told(&mut self, tx: &mut rune::Tx) {
        if let Some(write) = self.call_tray_notice.tell() {
            self.write_call_tray_notice(write, tx);
        }
    }

    /// Writes that the device was told, and whatever change waited for it.
    fn write_call_tray_notice(&mut self, write: crate::device_settings::Write, tx: &mut rune::Tx) {
        self.run_write(
            write,
            |shell, ok, tx| {
                if let Some(next) = shell.call_tray_notice.written(ok) {
                    shell.write_call_tray_notice(next, tx);
                }
            },
            tx,
        );
    }

    /// The write still waiting, for the window closing.
    pub(super) fn call_tray_notice_pending(&self) -> Option<crate::device_settings::Write> {
        self.call_tray_notice.pending_write()
    }

    /// The call as the tray's menu shows it, while there is one.
    pub(super) fn tray_call(&self) -> Option<TrayCall> {
        let active = self.call.active()?;
        let (channel, server) = self.call_place_names();
        Some(TrayCall {
            account: active.account,
            attempt: active.attempt,
            channel: active.channel,
            place: crate::strings::tray_in_call(channel, server),
            mic_on: !active.settings.audio.mic_muted(),
        })
    }

    /// The tray's Turn off (on) microphone, made for `call`: only while it is still the call.
    pub(super) fn tray_call_mic(&mut self, call: &TrayCall) {
        if self.is_call(call) {
            self.call_press(Event::MicPressed);
        }
    }

    /// The tray's Leave call, made for `call`: only while it is still the call.
    pub(super) fn tray_call_leave(&mut self, call: &TrayCall) {
        if self.is_call(call) {
            self.call_press(Event::LeavePressed {
                account: call.account,
                channel: call.channel,
            });
        }
    }

    /// Whether `call` is still the call under way: the same account and attempt.
    fn is_call(&self, call: &TrayCall) -> bool {
        self.call
            .active()
            .is_some_and(|active| active.account == call.account && active.attempt == call.attempt)
    }
}
