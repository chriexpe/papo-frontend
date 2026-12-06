//! The keyboard and pointer on a recording's trim in the editor
//! (`docs/design.md` §14.10, the audio editor): drags on the timeline and
//! its handles, the stage's and the handles' keys, a screen reader's steps,
//! and the Start and End fields. Playing is `trim_editing`'s.

use rune::{Drag, Key, KeyEvent, Phase, TextEdit, Tx};

use super::Shell;
use super::trim_editing::HANDLE_GRAB_PT;
use crate::image_editor::trim::{Handle, STAGE_STEP_US, share_of};

impl Shell {
    /// A drag on the timeline: near a handle it moves the handle, elsewhere
    /// the playhead.
    pub(crate) fn editor_trim_drag(&mut self, drag: &Drag) {
        let width_pt = drag.w.max(1.0);
        let share = drag.x / width_pt;
        let grab = HANDLE_GRAB_PT / width_pt;
        let Some(edit) = self.trim_edit() else {
            return;
        };
        match drag.phase {
            Phase::Down => edit.press(share, grab),
            Phase::Move => edit.drag(share),
            Phase::Up => edit.release(),
        }
        // A handle moved: the playhead stayed, and so does the player.
        if self.trim_edit().is_some_and(|edit| edit.held.is_none()) {
            self.follow_playhead();
        }
    }

    /// A drag on `handle` itself, on a timeline `width_pt` wide: it follows
    /// the pointer from where the handle was.
    pub(crate) fn editor_trim_handle_drag(
        &mut self,
        handle: Handle,
        drag: &mut Drag,
        width_pt: f32,
    ) {
        let Some(edit) = self.trim_edit() else {
            return;
        };
        let duration = edit.trim.duration_us();
        match drag.phase {
            Phase::Down => {
                let kept = edit.trim.kept();
                let at = match handle {
                    Handle::Start => kept.start_us,
                    Handle::End => kept.end_us,
                };
                drag.data = share_of(at, duration);
                edit.held = Some(handle);
            }
            Phase::Move => {
                edit.drag(drag.data + drag.dx / width_pt.max(1.0));
                let kept = edit.trim.kept();
                let at_us = match handle {
                    Handle::Start => kept.start_us,
                    Handle::End => kept.end_us,
                };
                self.editor_preview_at(at_us);
            }
            Phase::Up => edit.release(),
        }
    }

    /// A key on the timeline: Space plays, ← → move the playhead (⇧ a
    /// frame), I and O put the start and end at it, Home and End take it to
    /// the kept part's ends, 0 keeps everything again.
    pub(crate) fn editor_trim_stage_key(&mut self, key: &KeyEvent) -> bool {
        if key.mods.ctrl || key.mods.alt || key.mods.logo {
            return false;
        }
        if matches!(&key.key, Key::Text(text) if text == " ") {
            self.editor_trim_toggle_play();
            return true;
        }
        let Some(edit) = self.trim_edit() else {
            return false;
        };
        let step = if key.mods.shift {
            edit.trim.fine_step_us()
        } else {
            STAGE_STEP_US
        };
        let playhead = edit.trim.playhead_us;
        match &key.key {
            Key::Left => edit.trim.seek(playhead.saturating_sub(step)),
            Key::Right => edit.trim.seek(playhead.saturating_add(step)),
            Key::Home => edit.trim.seek(edit.trim.kept().start_us),
            Key::End => edit.trim.seek(edit.trim.kept().end_us),
            Key::Text(text) => match text.as_str() {
                "i" | "I" | "o" | "O" | "0" if !edit.adjustable => return false,
                "i" | "I" => edit.trim.set(Handle::Start, playhead),
                "o" | "O" => edit.trim.set(Handle::End, playhead),
                "0" => edit.trim.reset(),
                _ => return false,
            },
            _ => return false,
        }
        edit.show_kept();
        self.follow_playhead();
        true
    }

    /// A screen reader's increase or decrease on `handle`: one plain step
    /// per `delta`.
    pub(crate) fn editor_trim_handle_step(&mut self, handle: Handle, delta: i32) {
        let Some(edit) = self.trim_edit() else {
            return;
        };
        let step = edit.trim.handle_step_us() * u64::from(delta.unsigned_abs());
        edit.trim.nudge(handle, step, delta < 0);
        edit.show_kept();
    }

    /// ← → on a handle: 0.1 s (a frame when frames are longer), ⇧ 1 s.
    pub(crate) fn editor_trim_handle_key(&mut self, handle: Handle, key: &KeyEvent) -> bool {
        if key.mods.ctrl || key.mods.alt || key.mods.logo {
            return false;
        }
        let Some(edit) = self.trim_edit() else {
            return false;
        };
        let step = if key.mods.shift {
            STAGE_STEP_US
        } else {
            edit.trim.handle_step_us()
        };
        match &key.key {
            Key::Left => edit.trim.nudge(handle, step, true),
            Key::Right => edit.trim.nudge(handle, step, false),
            _ => return false,
        }
        edit.show_kept();
        true
    }

    /// The Start field's text.
    pub(crate) fn editor_trim_start_mut(&mut self) -> &mut TextEdit {
        self.trim_field_mut(Handle::Start)
    }

    /// The End field's text.
    pub(crate) fn editor_trim_end_mut(&mut self) -> &mut TextEdit {
        self.trim_field_mut(Handle::End)
    }

    fn trim_field_mut(&mut self, handle: Handle) -> &mut TextEdit {
        let Shell {
            editor,
            search_spare,
            ..
        } = self;
        if let Some(edit) = editor.as_mut().and_then(|open| open.editor.trim.as_mut()) {
            return edit.field_mut(handle);
        }
        *search_spare = TextEdit::new("");
        search_spare
    }

    /// Enter in the Start or End field moves its handle to the typed time;
    /// Ctrl+Enter saves, as from the name field.
    pub(crate) fn editor_trim_field_key(
        &mut self,
        handle: Handle,
        key: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        if !matches!(&key.key, Key::Enter) {
            return false;
        }
        if key.mods.ctrl {
            return self.editor_key(key, tx);
        }
        if let Some(edit) = self.trim_edit() {
            edit.commit(handle);
        }
        true
    }

    /// Reset: the whole recording kept again.
    pub(crate) fn editor_trim_reset(&mut self) {
        if let Some(edit) = self.trim_edit() {
            edit.trim.reset();
            edit.show_kept();
        }
    }

    /// Before Save: times still typed in the fields go to their handles.
    pub(super) fn commit_trim_fields(&mut self) {
        if let Some(edit) = self.trim_edit() {
            edit.commit(Handle::Start);
            edit.commit(Handle::End);
        }
    }
}
