//! Key routing. A key goes to the first of: setup, Settings while it shows, an open overlay
//! (leader menu, picker), the command line, the focused file tree, then the active keymap.

use super::fx::Tx;
use editor::editor::{Action, KeyCode, KeyInput, Keymap, Mode};

use super::{App, Overlay, Screen};

/// Whether `k` is a `⌘` shortcut on macOS. The Neovim keymap takes these as the classic one
/// does, as in Zed's Vim mode. Off macOS Control is the shortcut key, and Vim keeps it.
pub fn mac_shortcut(k: &KeyInput) -> bool {
    cfg!(target_os = "macos") && k.cmd && !k.ctrl
}

/// The classic keymap's window shortcuts. They work with no file open. Settings keeps them out.
pub fn classic_window_key(k: &KeyInput) -> Option<Action> {
    if !k.cmd {
        return None;
    }
    // Some platforms send `Ctrl ⇧ P` as an uppercase `P`.
    let code = match k.code {
        KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
        c => c,
    };
    Some(match code {
        KeyCode::Char('p') if k.shift => Action::Palette,
        KeyCode::Char('e') if k.shift => Action::FocusTree,
        KeyCode::Char('p') => Action::FindFile,
        KeyCode::Char('n') if !k.shift => Action::NewBuffer,
        KeyCode::Char('o') => Action::OpenProject,
        KeyCode::Char('f') if k.shift => Action::GrepProject,
        KeyCode::Char('b') => Action::ToggleTree,
        KeyCode::Char(',') => Action::Settings,
        KeyCode::Char('q') => Action::QuitAll { force: false },
        KeyCode::Tab if k.shift => Action::PrevBuffer,
        KeyCode::Tab => Action::NextBuffer,
        _ => return None,
    })
}

impl App {
    pub(crate) fn editor_window_focus(&mut self, floating: bool, focused: bool) {
        let switched = floating && self.floating_editor_active != focused;
        if (switched || (!focused && self.floating_editor_active == floating)) && matches!(self.overlay, Overlay::Leader(_)) {
            self.overlay = Overlay::None;
        }
        if floating {
            self.floating_editor_active = focused;
        } else if focused {
            // The main window came forward: its `:wq` must quit the app, not dock a popup that
            // is still open in the background.
            self.floating_editor_active = false;
        }
    }

    pub fn key(&mut self, mut k: KeyInput, tx: &mut Tx) {
        if let Screen::Setup(_) = self.screen {
            self.setup_key(k, tx);
            return;
        }
        // macOS's Close Window (`app_menu`). The editor view captures every key, so the menu
        // item never sees its shortcut: the key hides the app here, as the item does.
        if cfg!(target_os = "macos") && !crate::terminal() && self.is_close_window_key(&k) {
            self.overlay = Overlay::None;
            tx.hide_app();
            return;
        }
        if self.ed.keymap == Keymap::Vim && k.ctrl && k.code == KeyCode::Char('[') {
            k = KeyInput::plain(KeyCode::Esc);
        }
        // Settings covers the whole window, so it takes every key while it shows.
        if self.on_settings {
            self.settings_key(k, tx);
            return;
        }
        // F1 shows every key from anywhere, as Vim's F1 shows its help. F1 again closes it.
        if k.code == KeyCode::F(1) {
            let open = matches!(&self.overlay, Overlay::Pick(p) if p.kind == super::picker::PickKind::Keys);
            self.overlay = Overlay::None;
            if !open {
                self.open_key_list(String::new());
            }
            return;
        }
        // `Ctrl ⇧ P` (`⇧ ⌘ P` on macOS) opens the command palette in every keymap, as in Zed.
        // Again closes it. The palette holds the menu, which Linux and Windows do not show.
        if k.cmd && k.shift && matches!(k.code, KeyCode::Char('p' | 'P')) {
            let open = matches!(&self.overlay, Overlay::Pick(p) if p.kind == super::picker::PickKind::Commands);
            self.overlay = Overlay::None;
            if !open {
                self.open_picker(super::picker::PickKind::Commands);
            }
            return;
        }
        // Zoom and Reopen Closed Tab work in every keymap, with or without a file, as in a
        // desktop editor.
        if let Some(z) = super::view_cmds::Zoom::from_key(&k) {
            self.overlay = Overlay::None;
            self.zoom(z);
            return;
        }
        if super::view_cmds::is_reopen_key(&k) {
            self.overlay = Overlay::None;
            self.reopen_closed();
            return;
        }
        match &self.overlay {
            Overlay::Leader(group) => {
                let group = *group;
                self.leader_key(group, k, tx);
                return;
            }
            Overlay::Pick(_) => {
                self.picker_key(k, tx);
                return;
            }
            Overlay::Menu(_) => {
                self.menu_key(k, tx);
                return;
            }
            Overlay::None => {}
        }
        if self.find.is_some() && self.ed.has_doc() && self.find_key(k, tx) {
            return;
        }
        // `⌘ F` and `⌘ ⌥ F` open the find bar in a window: classic `Ctrl F` everywhere, and the
        // Neovim keymap's `⌘ F` on macOS. The terminal keeps the search line and `:%s/`.
        let shortcuts = self.ed.keymap == Keymap::Classic || mac_shortcut(&k);
        if shortcuts
            && k.cmd
            && !k.shift
            && !crate::terminal()
            && self.ed.has_doc()
            && self.ed.mode != Mode::Command
            && matches!(k.code, KeyCode::Char('f' | 'F'))
        {
            self.open_find(k.alt);
            return;
        }
        // An agent's proposal takes y, n and scrolling while it shows.
        if self.ed.mode != Mode::Command && self.proposal_key(k) {
            return;
        }
        if self.note.is_some() && k.code == KeyCode::Esc && self.ed.mode != Mode::Insert {
            self.note = None;
        }
        if self.ed.mode == Mode::Command {
            let actions = editor::vim::cmdline_key(&mut self.ed, k);
            self.after_keymap(actions, tx);
            return;
        }
        // A delete waits for `y` only while the tree keeps the keyboard.
        if !(self.tree.focus && self.tree.show) {
            self.tree.confirm = None;
        }
        if self.tree.focus && self.tree.show && self.tree_key(k, tx) {
            return;
        }
        if !self.ed.has_doc() || (self.panda.showing_todos && !self.is_todo_doc(self.ed.active)) {
            self.docless_key(k, tx);
            return;
        }
        if self.popup_key(k, tx) {
            return;
        }
        if k.cmd && !k.alt && !k.shift && matches!(k.code, KeyCode::Char('v' | 'V')) && self.panda_source_note() && !crate::terminal() {
            self.menu_pick("paste", tx);
            return;
        }
        if cfg!(windows) && !crate::terminal() && self.is_vim() && k.ctrl && !k.alt {
            let edit = match (k.code, k.shift) {
                (KeyCode::Char('z' | 'Z'), false) => Some("undo"),
                (KeyCode::Char('z' | 'Z'), true) => Some("redo"),
                (KeyCode::Char('c' | 'C'), false) => Some("copy"),
                (KeyCode::Char('v' | 'V'), false) => Some("paste"),
                _ => None,
            };
            if let Some(edit) = edit {
                self.menu_pick(edit, tx);
                return;
            }
        }
        // LSP keys every keymap shares: F2 renames, Ctrl+. (⌘. on macOS) lists code actions.
        if k.code == KeyCode::F(2) {
            self.start_rename();
            return;
        }
        if k.cmd && k.code == KeyCode::Char('.') && shortcuts {
            self.run_actions(vec![Action::CodeActions], tx);
            return;
        }
        // The Go menu: Back and Forward in every keymap, Go to Line and Go to Symbol in File in
        // the classic one. The Neovim keymap has `:N`, `Ctrl-o` and `SPC l s`.
        let go = super::goto::jump_key(&k).or_else(|| super::goto::classic_go_key(&k, cfg!(target_os = "macos")).filter(|_| shortcuts));
        if let Some(id) = go {
            self.run_command(id, tx);
            return;
        }
        // Shift+Alt+F formats, as in VS Code. With a selection, it formats the selection.
        if k.alt && k.shift && !k.cmd && matches!(k.code, KeyCode::Char('F' | 'f' | 'Ï')) && self.ed.keymap == Keymap::Classic {
            let sel = self.selection_chars().is_some();
            return self.format_doc(sel);
        }
        let before = self.ed.buf().version();
        let actions = match self.ed.keymap {
            Keymap::Vim => editor::vim::handle_key(&mut self.ed, k),
            Keymap::Classic => editor::classic::handle_key(&mut self.ed, k),
        };
        if self.ed.has_doc() && self.ed.buf().version() != before {
            self.edited();
            self.after_typing(k);
        } else if !matches!(k.code, KeyCode::Char(_)) || k.ctrl {
            self.completion = None;
        }
        self.after_keymap(actions, tx);
    }

    /// Whether `k` is the shortcut of macOS's Close Window: `⌘ W`, or `⇧ ⌘ W` where the window
    /// takes `⌘ W` (`close_window_key`).
    pub fn is_close_window_key(&self, k: &KeyInput) -> bool {
        let shift = self.close_window_key() == "mod+shift+w";
        k.cmd && !k.ctrl && !k.alt && k.shift == shift && matches!(k.code, KeyCode::Char('w' | 'W'))
    }

    fn after_keymap(&mut self, actions: Vec<Action>, tx: &mut Tx) {
        self.run_actions(actions, tx);
    }

    /// Keys with no file open: the leader, `:`, and the classic shortcuts that open things.
    fn docless_key(&mut self, k: KeyInput, tx: &mut Tx) {
        // `Ctrl-w h`, `w`, `p` or `Ctrl-w` give the keyboard to the tree, as in a file.
        if std::mem::take(&mut self.tree.window_key) {
            if let KeyCode::Char('h' | 'w' | 'p') = k.code {
                self.focus_tree();
            }
            return;
        }
        if self.ed.keymap == Keymap::Vim && k.ctrl && k.code == KeyCode::Char('w') {
            self.tree.window_key = true;
            return;
        }
        let actions = match (self.ed.keymap, k.code) {
            (Keymap::Vim, _) if mac_shortcut(&k) => classic_window_key(&k).into_iter().collect(),
            (Keymap::Vim, KeyCode::Char(c)) if c == self.ed.vim.leader && !k.ctrl => vec![Action::LeaderMenu],
            (Keymap::Vim, KeyCode::Char(':')) => {
                editor::vim::open_cmdline(&mut self.ed, ':', "");
                Vec::new()
            }
            (Keymap::Classic, _) => classic_window_key(&k).into_iter().collect(),
            _ => Vec::new(),
        };
        self.run_actions(actions, tx);
    }

    /// A key of the leader menu: a group opens, any other key runs its note command. The command
    /// palette remains available from the leader's `p` key.
    fn leader_key(&mut self, group: Option<char>, k: KeyInput, tx: &mut Tx) {
        self.overlay = Overlay::None;
        // `SPC Tab` toggles the two note workspaces. Tab is not a menu key, so it never
        // conflicts with a command in a leader group.
        if group.is_none() && k.code == KeyCode::Tab && !k.shift {
            self.panda_queue_ui("toggle-todos");
            return;
        }
        let KeyCode::Char(c) = k.code else { return };
        if group.is_none() {
            if c == super::palette::PALETTE_KEY {
                return self.run_actions(vec![Action::Palette], tx);
            }
            if super::palette::GROUPS.iter().any(|g| g.0 == c) {
                self.overlay = Overlay::Leader(Some(c));
                return;
            }
        }
        if let Some(cmd) = super::palette::leader_command(group, c) {
            // `SPC l n` is typed: it renames on the command line, as F2 does. The palette and
            // the menus ask in a dialog.
            if cmd.id == "rename" {
                return self.start_rename();
            }
            self.run_command(cmd.id, tx);
        }
    }

    /// Moves to the next (or previous) git change in the gutter.
    pub(super) fn jump_sign(&mut self, forward: bool) {
        if !self.ed.has_doc() {
            return;
        }
        let Some(m) = self.ed.buf().path.as_ref().and_then(|p| self.meta.get(p)) else {
            self.ed.message("no changes against HEAD");
            return;
        };
        let line = self.ed.cursor().line;
        // A change is a run of lines with signs: jump between the first lines of runs.
        let lines: std::collections::BTreeSet<usize> = m.signs.iter().map(|s| s.line).collect();
        let starts: Vec<usize> = lines.iter().copied().filter(|&l| l == 0 || !lines.contains(&(l - 1))).collect();
        let target = if forward {
            starts.iter().find(|&&l| l > line).or(starts.first())
        } else {
            starts.iter().rev().find(|&&l| l < line).or(starts.last())
        };
        match target.copied() {
            Some(l) => self.ed.set_cursor(editor::buffer::Pos::new(l, 0)),
            None => self.ed.message("no changes against HEAD"),
        }
    }
}
