//! The vim buffer behind the Quick Capture window.
//!
//! A capture is written with the editor's keys, as a note is, so the window draws a `TextArea`
//! rather than a plain field. The text lives in a scratch document of its own: the open note
//! keeps its own buffer, and nothing here is saved to the server until the capture is taken.

use editor::buffer::Buffer;
use editor::editor::{Doc, Mode};

use crate::app::App;

impl App {
    /// Binds the capture window's buffer and gives it the keys. Opening the window again reuses
    /// the buffer it already has, so a capture typed before is still there.
    pub fn panda_bind_capture(&mut self) {
        // The capture window owns the keys from now on, so a vim quit here closes the capture.
        self.floating_editor_active = false;
        if let Some(id) = self.panda.capture_doc {
            if let Some(i) = self.ed.docs.iter().position(|doc| doc.id == id) {
                self.ed.active = i;
                self.apply_doc_opts();
                return;
            }
            self.panda.capture_doc = None;
        }
        let buf = Buffer::empty().with_syntax("capture.md");
        let doc = Doc::new(buf);
        self.panda.capture_doc = Some(doc.id);
        self.ed.docs.push(doc);
        self.ed.active = self.ed.docs.len() - 1;
        // The window opens to write: Insert mode, where a key types instead of moving. Escape
        // still goes to Normal mode, and then the editor's keys work as in a note.
        if self.ed.keymap == editor::editor::Keymap::Vim {
            self.ed.mode = Mode::Insert;
        }
        self.apply_doc_opts();
    }

    /// Gives the keys to the capture window (`focused`) or back to the note. Both windows share
    /// one editor, so the buffer the keys reach has to follow the window that has them: a key in
    /// the capture window types a capture, and one in the note types the note.
    pub fn panda_capture_focus(&mut self, focused: bool) {
        // No capture window: the note has the keys already.
        if self.panda.capture_doc.is_none() {
            return;
        }
        if focused {
            self.floating_editor_active = false;
            let Some(id) = self.panda.capture_doc else { return };
            if let Some(i) = self.ed.docs.iter().position(|doc| doc.id == id) {
                self.ed.active = i;
                self.apply_doc_opts();
            }
            return;
        }
        // Back on the note: the buffer it had, or a new one from its draft.
        self.panda_bind_editor_doc();
    }

    /// What the capture window holds, as it stands.
    pub fn panda_capture_text(&self) -> String {
        let Some(id) = self.panda.capture_doc else { return String::new() };
        self.ed.docs.iter().find(|doc| doc.id == id).map(|doc| doc.buf.text()).unwrap_or_default()
    }

    /// Drops the capture buffer, so the next capture starts empty, and gives the keys back to
    /// the note the workspace had open.
    pub fn panda_close_capture(&mut self) {
        let Some(id) = self.panda.capture_doc else { return };
        self.panda.capture_doc = None;
        if let Some(i) = self.ed.docs.iter().position(|doc| doc.id == id) {
            self.ed.docs.remove(i);
            self.ed.active = self.ed.active.min(self.ed.docs.len().saturating_sub(1));
        }
        self.panda_bind_editor_doc();
    }
}

#[cfg(test)]
#[path = "panda_capture_tests.rs"]
mod tests;
