//! What the app saves when it quits (`App::on_quit`). On Linux a quit
//! (Ctrl+Q, the tray's Quit) ends the loop without closing the window
//! first, so `App::on_close` doesn't run for it: what closing saves (the
//! shown timeline's place, unsaved drafts, waiting settings, the window's
//! size and state) is saved here instead.
//!
//! Owns only that hook; what each save does is `window_closing`'s, which
//! runs once for a window however many hooks reach it.

use rune::Tx;

use super::Shell;

impl Shell {
    /// The app quits: it saves what closing the window saves.
    pub(crate) fn app_quitting(&mut self, tx: &mut Tx) {
        // The window that closes now goes with the app, not to the tray.
        self.window.quitting = true;
        self.window_closing(tx);
    }
}
