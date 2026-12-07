//! The editor's context menu and its desktop editing actions.

use super::fx::{PastedContent, PointerEvent, PopupItem, PopupMenu, Tx};
use editor::buffer::Pos;
use editor::editor::{Action, KeyCode, KeyInput, Keymap, Mode, VisualKind};

use super::{App, Overlay};

/// The menu's items: id, title, and the key hint for each keymap (Neovim, classic).
pub const ITEMS: &[(&str, &str, &str, &str)] = &[
    ("undo", "Undo", "u", "Ctrl Z"),
    ("redo", "Redo", "Ctrl R", "Ctrl Shift Z"),
    ("-", "", "", ""),
    ("cut", "Cut", "d", "Ctrl X"),
    ("copy", "Copy", "y", "Ctrl C"),
    ("paste", "Paste", "P", "Ctrl V"),
    ("delete", "Delete selection", "", ""),
    ("-", "", "", ""),
    ("all", "Select all", "ggVG", "Ctrl A"),
    ("-", "", "", ""),
    ("reveal-in-file-manager", crate::services::reveal::TITLE, "", ""),
    ("-", "", "", ""),
    ("definition", "Go to definition", "gd", "F12"),
    ("references", "Find references…", "SPC l r", ""),
    ("rename", "Rename symbol…", "SPC l n", "F2"),
    ("actions", "Code actions…", "SPC l a", "Ctrl ."),
    ("-", "", "", ""),
    ("grep", "Find in project…", "SPC /", "Ctrl ⇧ F"),
];

/// The in-app menu while it shows: where, and the highlighted row.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub sel: usize,
}

impl App {
    /// A right-click in the text area: move the cursor there unless the click is inside the
    /// selection, then open the menu.
    pub fn context_menu(&mut self, e: PointerEvent, tx: &mut Tx) {
        let workspace_editor = self.is_panda_doc(self.ed.active) || self.is_todo_doc(self.ed.active);
        if !self.ed.has_doc() || self.on_settings || (!workspace_editor && (!self.cfg.mouse.enabled || !self.cfg.mouse.right_click)) {
            return;
        }
        tx.instant();
        if let Some(pos) = self.pos_at(e.x, e.y) {
            let inside = self.selection_chars().is_some_and(|(a, b)| {
                let i = self.ed.buf().idx(pos);
                i >= a && i < b
            });
            if !inside {
                if matches!(self.ed.mode, Mode::Visual(_)) {
                    editor::vim::handle_key(&mut self.ed, KeyInput::plain(KeyCode::Esc));
                }
                self.ed.doc_mut().view.anchor = None;
                self.ed.set_cursor(pos);
            }
        }
        let has_sel = self.selection_chars().is_some();
        let has_path = self.ed.buf().path.is_some();
        if super::fx::NATIVE_MENU {
            let mut menu = PopupMenu::new();
            for &(id, title, _, _) in ITEMS {
                if id == "-" {
                    menu = menu.separator();
                    continue;
                }
                let mut item = PopupItem::new(id, title.into());
                if matches!(id, "cut" | "copy" | "delete") {
                    item = item.enabled(has_sel);
                }
                if id == "undo" {
                    item = item.enabled(self.ed.buf().can_undo());
                }
                if id == "reveal-in-file-manager" {
                    item = item.enabled(has_path);
                }
                menu = menu.item(item);
            }
            if self.is_panda_doc(self.ed.active) && self.panda.active.is_some() {
                menu = menu.separator().item(PopupItem::new("preview-note", "Preview note".into()));
                if !self.panda.trash {
                    menu = menu.item(PopupItem::new("add-attachment", "Add attachment…".into()))
                        .item(PopupItem::new("paste-image", "Paste image".into()));
                }
            }
            tx.popup_menu(menu, e.window(), |s: &mut App, picked, tx| {
                if let Some(id) = picked {
                    s.menu_pick(id, tx);
                }
            });
        } else {
            self.overlay = Overlay::Menu(Menu { x: e.window_x, y: e.window_y, sel: first_item() });
        }
    }

    /// Keys while the in-app menu shows.
    pub fn menu_key(&mut self, k: KeyInput, tx: &mut Tx) {
        let Overlay::Menu(m) = &mut self.overlay else { return };
        let ids: Vec<usize> = (0..ITEMS.len()).filter(|&i| ITEMS[i].0 != "-").collect();
        let at = ids.iter().position(|&i| i == m.sel).unwrap_or(0);
        match k.code {
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => m.sel = ids[(at + 1) % ids.len()],
            KeyCode::Up | KeyCode::Char('k') => m.sel = ids[(at + ids.len() - 1) % ids.len()],
            KeyCode::Enter | KeyCode::Char(' ') => {
                let id = ITEMS[m.sel].0;
                self.overlay = Overlay::None;
                self.menu_pick(id, tx);
            }
            _ => self.overlay = Overlay::None,
        }
    }

    pub fn menu_pick(&mut self, id: &str, tx: &mut Tx) {
        self.overlay = Overlay::None;
        match id {
            "undo" | "redo" if self.is_vim() => {
                let before = self.ed.buf().version();
                editor::vim::desktop_undo(&mut self.ed, id == "redo");
                if self.ed.buf().version() != before {
                    self.edited();
                }
            }
            "undo" | "redo" => self.run_command(id, tx),
            "preview-note" => self.panda_queue_ui("preview"),
            "add-attachment" => self.panda_choose_attachment(tx),
            "paste-image" if self.panda_source_note() => self.paste_note_clipboard(tx),
            "cut" | "copy" | "delete" => {
                let Some((a, b)) = self.selection_chars() else { return };
                if id != "delete" {
                    let text = self.ed.buf().slice(a, b);
                    let linewise = self.ed.mode == Mode::Visual(VisualKind::Line);
                    self.ed.regs.set(None, editor::editor::Reg { text: text.clone(), linewise }, id == "copy");
                    tx.copy(text);
                }
                if id != "copy" {
                    let doc = self.ed.doc_mut();
                    let at = doc.buf.pos(a);
                    doc.buf.begin(at);
                    doc.buf.remove(a, b);
                    doc.buf.commit(at);
                    self.edited();
                }
                if id != "copy" {
                    self.leave_selection(Some(a));
                }
            }
            "paste" if self.panda_source_note() && !crate::terminal() => self.paste_note_clipboard(tx),
            "paste" => self.paste_system_text(tx),
            "all" => {
                let last = self.ed.buf().last_line();
                let end = Pos::new(last, self.ed.buf().line_len(last));
                match self.ed.keymap {
                    Keymap::Vim => {
                        self.ed.mode = Mode::Visual(VisualKind::Line);
                        self.ed.doc_mut().view.anchor = Some(Pos::new(0, 0));
                    }
                    Keymap::Classic => self.ed.doc_mut().view.anchor = Some(Pos::new(0, 0)),
                }
                self.ed.set_cursor(end);
            }
            "reveal-in-file-manager" => {
                if let Some(path) = self.ed.buf().path.clone() {
                    tx.reveal(path);
                }
            }
            "definition" => self.run_actions(vec![Action::GotoDefinition], tx),
            "references" => self.references(),
            "rename" => self.ask_rename(tx),
            "actions" => self.run_actions(vec![Action::CodeActions], tx),
            "grep" => {
                let cur = self.ed.cursor();
                let (a, b) = editor::vim::word_range_at(self.ed.buf(), cur);
                let word = self.selection_chars().map(|(a, b)| self.ed.buf().slice(a, b)).unwrap_or_else(|| self.ed.buf().slice(a, b));
                self.open_picker(super::PickKind::Grep);
                if !word.contains('\n') {
                    for c in word.chars() {
                        self.picker_key(KeyInput::ch(c), tx);
                    }
                }
            }
            _ => {}
        }
    }

    fn paste_system_text(&mut self, tx: &mut Tx) {
        let doc_id = self.ed.doc().id;
        tx.read_clipboard(move |app: &mut App, content, _| {
            if app.ed.has_doc() && app.ed.doc().id == doc_id {
                app.insert_system_text(content.text());
            }
        });
    }

    fn paste_note_clipboard(&mut self, tx: &mut Tx) {
        let note = self.panda.active.as_ref().map(|note| note.id.clone());
        let server = self.panda.server_url.clone();
        tx.read_note_paste(move |app, paste, _| {
            if !app.panda_source_note() || app.panda.server_url != server
                || app.panda.active.as_ref().map(|active| &active.id) != note.as_ref()
            {
                return;
            }
            match paste {
                PastedContent::Image(url) => app.panda_upload_clipboard_image(url),
                PastedContent::Text(text) => app.insert_system_text(&text),
            }
        });
    }

    fn insert_system_text(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        if text.is_empty() { return; }
        let selection = self.selection_chars();
        let cursor = self.ed.cursor();
        let buf = &mut self.ed.doc_mut().buf;
        buf.commit(cursor);
        buf.begin(cursor);
        let at = if let Some((start, end)) = selection {
            buf.remove(start, end);
            buf.pos(start)
        } else {
            cursor
        };
        let end = buf.insert(at, &text);
        buf.commit(end);
        self.leave_selection(None);
        let allow_eol = self.ed.mode == Mode::Insert || self.ed.keymap == Keymap::Classic;
        self.ed.set_cursor(self.ed.buf().clamp(end, allow_eol));
        self.edited();
    }

    /// The selection as a char range `[a, b)`, for the active keymap and mode.
    pub fn selection_chars(&self) -> Option<(usize, usize)> {
        if !self.ed.has_doc() {
            return None;
        }
        let doc = self.ed.doc();
        let anchor = doc.view.anchor?;
        let cur = doc.view.cursor;
        let (s, e) = if anchor <= cur { (anchor, cur) } else { (cur, anchor) };
        let buf = &doc.buf;
        match (self.ed.keymap, self.ed.mode) {
            (Keymap::Vim, Mode::Visual(VisualKind::Line)) => {
                let end = if e.line < buf.last_line() { buf.idx(Pos::new(e.line + 1, 0)) } else { buf.len_chars() };
                Some((buf.idx(Pos::new(s.line, 0)), end))
            }
            (Keymap::Vim, Mode::Visual(_)) => Some((buf.idx(s), (buf.idx(e) + 1).min(buf.len_chars()))),
            (Keymap::Classic, _) => (s != e).then(|| (buf.idx(s), buf.idx(e))),
            _ => None,
        }
    }

    /// Ends Visual mode or the classic selection, with the cursor at char `at` when given.
    pub(super) fn leave_selection(&mut self, at: Option<usize>) {
        if self.ed.keymap == Keymap::Vim && matches!(self.ed.mode, Mode::Visual(_)) {
            self.ed.mode = Mode::Normal;
        }
        self.ed.doc_mut().view.anchor = None;
        if let Some(a) = at {
            let p = self.ed.buf().pos(a);
            self.ed.set_cursor(p);
        }
    }
}

fn first_item() -> usize {
    ITEMS.iter().position(|i| i.0 != "-").unwrap_or(0)
}
