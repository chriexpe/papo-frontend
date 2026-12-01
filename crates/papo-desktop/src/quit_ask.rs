//! The questions before Papo quits: "Leave the call and quit?" (`docs/design.md` §17.8) while
//! in a call, then "Quit while uploading?" (§14, Open: uploads don't resume) while a message is
//! still preparing or uploading, since what is cut off may need to be sent again. Ctrl+Q,
//! Ctrl+W, the tray's Quit and the window's close request (its close button, the window
//! manager, Alt+F4) all come here. Closing to the tray asks neither: the call and the uploads go
//! on.
//!
//! Owns the questions and what answering does. The call is left only once every question is
//! answered, through the fenced control path; the exit fence then shuts the SDK down, which
//! drains what is left of any call and lets go of its devices. Whether anything uploads is read from
//! the SDK's outgoing queues.

use papo_sdk::{OperationKind, OperationState, OutgoingSnapshot};
use rune::{CloseResponse, El, Tx};

use crate::confirm::{Question, confirm};
use crate::design::Look;
use crate::shell::Shell;
use crate::strings;

/// The element key of "Quit while uploading?".
pub(crate) const QUIT_ASK_KEY: &str = "quit-uploading";
/// The element key of "Leave the call and quit?".
pub(crate) const CALL_QUIT_KEY: &str = "quit-call";

/// What was asked for while a question waits: in a call, or while an upload runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leaving {
    /// Quit (Ctrl+Q).
    Quit,
    /// Close the window (Ctrl+W, its close button): to the tray while one
    /// shows the icon and Close to tray is on, else it ends the app too.
    Close,
}

/// Whether `queue` holds a message whose files are still being prepared
/// or uploaded: one that quitting would cut off.
pub(crate) fn uploading(queue: &OutgoingSnapshot) -> bool {
    queue.operations.iter().any(|operation| {
        let has_files = matches!(
            operation.kind.as_ref(),
            OperationKind::Message(message) if !message.attachments.is_empty()
        );
        has_files
            && matches!(
                operation.state,
                OperationState::Preparing | OperationState::Sending
            )
    })
}

/// The question over the dimmed app; Cancel has the keyboard.
pub(crate) fn view(look: &Look) -> El {
    let question = Question {
        key: QUIT_ASK_KEY,
        title: strings::quit_uploading_title(),
        body: Some(strings::quit_uploading_body()),
        shown: None,
        note: None,
        cancel_key: "quit-uploading-cancel",
        cancel: strings::button_cancel(),
        confirm_key: "quit-uploading-confirm",
        confirm: strings::quit_uploading_confirm(),
        danger: true,
    };
    confirm(question, Shell::stay, Shell::leave_anyway, look)
}

/// "Leave the call and quit?", for the call in `channel` on `server`; Cancel has the keyboard.
pub(crate) fn call_view(channel: &str, server: &str, look: &Look) -> El {
    let body = strings::call_quit_body(channel, server);
    let question = Question {
        key: CALL_QUIT_KEY,
        title: strings::call_quit_title(),
        body: Some(&body),
        shown: None,
        note: None,
        cancel_key: "quit-call-cancel",
        cancel: strings::button_cancel(),
        confirm_key: "quit-call-confirm",
        confirm: strings::call_quit_action(),
        danger: true,
    };
    confirm(
        question,
        Shell::stay_in_call,
        Shell::leave_call_and_quit,
        look,
    )
}

impl Shell {
    /// Ctrl+Q, Ctrl+W or the tray's Quit: leaves at once, or asks first while in a call or while
    /// an upload runs. A close that hides to the tray asks nothing.
    pub(crate) fn leave_or_ask(&mut self, leaving: Leaving, tx: &mut Tx) {
        if leaving == Leaving::Close && self.hides_to_tray() {
            self.hide_to_tray(tx);
            return;
        }
        if self.call.active().is_some() {
            self.leaving_call = Some(leaving);
            return;
        }
        self.leave_unless_uploading(leaving, tx);
    }

    /// Allows the window to close unless leaving a call or an upload needs confirmation.
    pub(crate) fn close_requested(&mut self, tx: &mut Tx) -> CloseResponse {
        // Hidden to the tray, the call and the uploads go on: nothing to ask.
        if self.hides_to_tray() {
            return CloseResponse::Close;
        }
        if self.call.active().is_some() {
            self.leaving_call = Some(Leaving::Close);
            return CloseResponse::Defer;
        }
        if self.uploading_anywhere() {
            self.leaving = Some(Leaving::Close);
            return CloseResponse::Defer;
        }
        // The app keeps running without its window only for the tray.
        tx.quit();
        CloseResponse::Close
    }

    /// Cancel, Escape or Return: the app stays, the uploads go on.
    pub(crate) fn stay(&mut self) {
        self.leaving = None;
    }

    /// Cancel on "Leave the call and quit?": the app and the call stay.
    pub(crate) fn stay_in_call(&mut self) {
        self.leaving_call = None;
    }

    /// Leave and quit: Papo quits, asking first while an upload runs; the call is left only once
    /// every question is answered (`leave`), so Cancel on the upload question keeps the app and
    /// the call. A close answered so quits even if a tray has come meanwhile: the person chose
    /// to leave.
    pub(crate) fn leave_call_and_quit(&mut self, tx: &mut Tx) {
        if self.leaving_call.take().is_none() {
            return;
        }
        self.leave_unless_uploading(Leaving::Quit, tx);
    }

    /// The call ended while "Leave the call and quit?" waited: there is nothing left to ask
    /// about it, so Papo leaves as asked (asking first while an upload runs), as the upload
    /// question does once its uploads end. Returns whether it did.
    pub(crate) fn call_ended_while_asking(&mut self, tx: &mut Tx) -> bool {
        if self.leaving_call.is_none() || self.call.active().is_some() {
            return false;
        }
        if let Some(leaving) = self.leaving_call.take() {
            self.leave_unless_uploading(leaving, tx);
        }
        true
    }

    /// Leaves as asked, or asks first while an upload runs.
    fn leave_unless_uploading(&mut self, leaving: Leaving, tx: &mut Tx) {
        if self.uploading_anywhere() {
            self.leaving = Some(leaving);
            return;
        }
        self.leave(leaving, tx);
    }

    /// A queue changed: if you asked to leave and the uploads have since
    /// ended, Papo leaves as asked. Returns whether it did.
    pub(crate) fn uploads_ended(&mut self, tx: &mut Tx) -> bool {
        if self.leaving.is_none() || self.uploading_anywhere() {
            return false;
        }
        self.leave_anyway(tx);
        true
    }

    /// Quit (or close) after all.
    pub(crate) fn leave_anyway(&mut self, tx: &mut Tx) {
        if let Some(leaving) = self.leaving.take() {
            self.leave(leaving, tx);
        }
    }

    /// Does what was asked for: a close hides to the tray when one shows
    /// the icon, else it quits, as Quit does. A close that follows the
    /// question doesn't ask again (`Tx::close_window` isn't a close
    /// request).
    fn leave(&mut self, leaving: Leaving, tx: &mut Tx) {
        match leaving {
            Leaving::Close if self.hides_to_tray() => self.hide_to_tray(tx),
            Leaving::Quit | Leaving::Close => {
                // Every question answered: the call, if any, is left now, through the fenced
                // control path; the exit fence drains whatever is left of it.
                if let Some((account, channel)) = self
                    .call
                    .active()
                    .map(|active| (active.account, active.channel))
                {
                    self.call_press(crate::call::Event::LeavePressed { account, channel });
                }
                tx.quit();
            }
        }
    }
}
