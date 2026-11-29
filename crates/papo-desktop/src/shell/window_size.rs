//! The window's size and state from the shell's side (`crate::window_size`):
//! hearing the window system's reports, and writing what the window closed
//! as.

use rune::Tx;

use super::Shell;
use crate::device_settings::Write;
use crate::window_size::Sample;

impl Shell {
    /// The window system reported the window's size and state
    /// (`App::on_window_geometry`): kept for when the window closes.
    /// Nothing the view reads changes, so no frame follows.
    pub(crate) fn window_geometry(&mut self, geometry: rune::WindowGeometry, _tx: &mut Tx) -> bool {
        self.window_size.reported(Sample::of(geometry));
        false
    }

    /// The window closes: what it closed as is written.
    pub(super) fn window_size_closing(&mut self, tx: &mut Tx) {
        if let Some(write) = self.window_size.closing() {
            self.write_window_size(write, tx);
        }
    }

    /// Writes the window's size and state, and whatever change waited for
    /// it.
    fn write_window_size(&mut self, write: Write, tx: &mut Tx) {
        self.run_write(
            write,
            |shell, ok, tx| {
                if let Some(next) = shell.window_size.written(ok) {
                    shell.write_window_size(next, tx);
                }
            },
            tx,
        );
    }
}
