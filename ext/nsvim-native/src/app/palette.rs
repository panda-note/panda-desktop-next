//! The command palette and the leader menu. The palette lists the editor's commands; the
//! leader menu (`SPC` in the Neovim keymap) exposes only note-focused commands.
//! `Ctrl ⇧ P` (`⇧ ⌘ P` on macOS) opens the palette in every keymap, `SPC p` and `:Commands` in
//! the Neovim keymap. On Linux and Windows nsvim's own title bar hides the window's menu bar,
//! and the terminal editor has no menu, so the palette must hold every item of the menu.
//! `app_menu_tests` checks this.

use editor::editor::{Action, Keymap, Mode};

use super::App;
use super::fx::Tx;

/// One command: a row of the palette and a key of the leader menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    /// What the palette shows and filters on.
    pub label: &'static str,
    /// What `run_command` gets.
    pub id: &'static str,
    /// The keys after the leader: `f`, or a group and a key, `g n`. See `GROUPS`.
    pub leader: &'static str,
    /// The Neovim keymap's own keys, when it has some besides the leader (`u`, `gd`). The
    /// palette shows them before the leader keys.
    pub vim: &'static str,
    /// The keys in the classic keymap. `Mod` is `⌘` on macOS and `Ctrl` elsewhere. Keys that
    /// differ more come as the Mac's, `|`, and the others' (`⌘ L|Ctrl G`).
    pub classic: &'static str,
}

const fn cmd(label: &'static str, id: &'static str, leader: &'static str, vim: &'static str, classic: &'static str) -> Command {
    Command { label, id, leader, vim, classic }
}

/// The leader menu's groups: the key that opens one, and its name. A command whose label
/// starts with the name and `: ` shows without that part in the group.
pub const GROUPS: &[(char, &str)] = &[('y', "Edit"), ('u', "Note")];

/// Commands exposed by the Space menu in Panda Note. The app still has editor internals, but
/// note users should not see source-control, project, LSP, pane, or agent commands here.
pub(crate) const NOTE_LEADER_COMMANDS: &[&str] = &[
    "search-notes",
    "new-note",
    "new-todo",
    "trash-note",
    "rename-note",
    "format-note",
    "pin-note",
    "archive-note",
    "capture",
    "today-journal",
    "preview-note",
    "settings",
    "quit",
    "keys",
    "pop-out-note",
    "pin-note-window",
    "find-in-file",
    "replace-in-file",
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "all",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
    "keymap=neovim",
    "keymap=classic",
    "theme=dark",
    "theme=light",
    "theme=system",
    "theme=toggle",
];

/// `SPC p`: the leader menu's key for the palette itself, which the palette does not list.
pub const PALETTE_KEY: char = 'p';

/// The commands, in the order the empty palette and the leader menu show them.
pub const COMMANDS: &[Command] = &[
    cmd("Find file…", "find", "f", "", "Mod P"),
    cmd("Open project…", "project", "o", "", "Mod O"),
    cmd("Open folder…", "folder", "O", "", ""),
    cmd("Toggle file tree", "tree", "e", "", "Mod B"),
    cmd("Find in project…", "grep", "u f", "", ""),
    cmd("Search notes…", "search-notes", "/", "", "Mod ⇧ F"),
    cmd("Find in file…", "find-in-file", "y f", "/", "Mod F"),
    cmd("Replace in file…", "replace-in-file", "y s", ":s", "Mod ⌥ F"),
    cmd("Buffers…", "buffers", "b", "", ""),
    cmd("New file", "new", "u n", ":enew", ""),
    cmd("New note", "new-note", "n", "", "Mod N"),
    cmd("New Todo", "new-todo", "t", "", ""),
    cmd("Trash note", "trash-note", "d", "", ""),
    cmd("Rename note…", "rename-note", "r", "", ""),
    cmd("Format note", "format-note", "f", "", ""),
    cmd("Quick Capture…", "capture", "c", "", "Ctrl ⇧ Space"),
    cmd("Open today's journal", "today-journal", "j", "", "Mod ⇧ J"),
    cmd("Preview note", "preview-note", "v", "", ""),
    cmd("Open note in floating window", "pop-out-note", "u o", "", "Mod ⇧ O"),
    cmd("Pin the note window", "pin-note-window", "u t", "", ""),
    cmd("Toggle menu bar", "show-menus", "u m", "", ""),
    cmd("Save", "save", "w", "", "Mod S"),
    cmd("Save all", "save-all", "W", ":wa", ""),
    cmd("Close tab", "close", "q", "", "Mod W"),
    cmd("Reopen closed tab", "reopen", "t u", "", "Mod ⇧ T"),
    cmd("Quit", "quit", "Q", ":qa", "Mod Q"),
    cmd("Diagnostics…", "diagnostics", "d", "", ""),
    cmd("Open settings…", "settings", ",", "", "Mod ,"),
    cmd("Check for updates…", "update", "u U", ":Update", ""),
    cmd("Show every key…", "keys", "?", "", "F1"),
    cmd("Open the NsVim website", "website", "u W", "", ""),
    cmd("Report an issue…", "report-issue", "u I", "", ""),
    cmd("Git: next change", "git-next", "g n", "", ""),
    cmd("Git: previous change", "git-prev", "g p", "", ""),
    cmd("Git: status in the tree", "git-status", "g s", "", "Mod ⇧ E"),
    cmd("Git: toggle line blame", "git-blame", "g b", "", ""),
    cmd("Go to line…", "line", "u g", ":N, NG", "⌘ L|Ctrl G"),
    cmd("Go to symbol in file…", "symbols", "l s", "", "Mod ⇧ O"),
    cmd("Back", "back", "[", "Ctrl o", "⌃ -|Ctrl Alt -"),
    cmd("Forward", "forward", "]", "Ctrl i", "⌃ ⇧ -|Ctrl ⇧ -"),
    cmd("Go to definition", "definition", "l d", "gd", "F12"),
    cmd("Find references…", "references", "l r", "", ""),
    cmd("Hover", "hover", "l h", "K", ""),
    cmd("Rename symbol…", "rename", "l n", "", "F2"),
    cmd("Code actions…", "actions", "l a", "", "Mod ."),
    cmd("Format document", "format", "l f", ":Format", "⇧ Alt F"),
    cmd("Format selection", "format-selection", "l F", "", ""),
    cmd("Agent: list outside changes…", "outside", "a l", "", ""),
    cmd("Agent: clear change marks", "clear-outside", "a c", "", ""),
    cmd("Agent: show the next proposal", "proposal", "a p", "", ""),
    cmd("Agent: clear the note", "clear-note", "a n", "", ""),
    cmd("Next tab", "next", "t n", "gt", "Ctrl Tab"),
    cmd("Previous tab", "prev", "t p", "gT", "Ctrl ⇧ Tab"),
    cmd("Close other tabs", "close-others", "t o", "", ""),
    cmd("Close tabs to the left", "close-left", "t l", "", ""),
    cmd("Close tabs to the right", "close-right", "t r", "", ""),
    cmd("Close clean tabs", "close-clean", "t c", "", ""),
    cmd("Close all tabs", "close-all", "t a", "", ""),
    cmd("Pane: split right", "split-right", "s v", "Ctrl w v", "Mod \\"),
    cmd("Pane: split down", "split-down", "s s", "Ctrl w s", ""),
    cmd("Pane: focus next", "pane-next", "s n", "Ctrl w l", ""),
    cmd("Pane: focus previous", "pane-prev", "s p", "Ctrl w k", ""),
    cmd("Pane: close", "pane-close", "s c", "Ctrl w c", ""),
    cmd("Undo", "undo", "y u", "u", "Mod Z"),
    cmd("Redo", "redo", "y r", "Ctrl r", "Mod ⇧ Z"),
    cmd("Cut", "cut", "y x", "d", "Mod X"),
    cmd("Copy", "copy", "y y", "y", "Mod C"),
    cmd("Paste", "paste", "y p", "p", "Mod V"),
    cmd("Select all", "all", "y a", "ggVG", "Mod A"),
    cmd("Toggle comment", "comment", "y c", "gcc", "Mod /"),
    cmd("Move line up", "line-up", "y k", "", "Alt ↑"),
    cmd("Move line down", "line-down", "y j", "", "Alt ↓"),
    cmd("Delete line", "delete-line", "y d", "dd", "Mod ⇧ K"),
    cmd("Indent", "indent", "y >", ">>", "Mod ]"),
    cmd("Outdent", "outdent", "y <", "<<", "Mod ["),
    cmd("Toggle soft wrap", "wrap", "u w", "", ""),
    cmd("Zoom in", "zoom-in", "u +", "", "Mod ="),
    cmd("Zoom out", "zoom-out", "u -", "", "Mod -"),
    cmd("Reset zoom", "zoom-reset", "u 0", "", "Mod 0"),
    cmd("Keymap: Neovim", "keymap=neovim", "u v", "", ""),
    cmd("Keymap: classic", "keymap=classic", "u c", "", ""),
    cmd("Theme: dark", "theme=dark", "u D", "", ""),
    cmd("Theme: light", "theme=light", "u l", "", ""),
    cmd("Theme: follow the OS", "theme=system", "u s", "", ""),
    cmd("Toggle dark / light", "theme=toggle", "u d", "", ""),
    cmd("Pin note", "pin-note", "u p", "", ""),
    cmd("Archive note", "archive-note", "u a", "", ""),
];

/// The leader menu of `group` (`None`: the top level): key, label, and whether it opens a group.
pub fn leader_menu(group: Option<char>) -> Vec<(char, String, bool)> {
    let mut out = Vec::new();
    match group {
        None => {
            for c in COMMANDS.iter().filter(|c| NOTE_LEADER_COMMANDS.contains(&c.id)) {
                if let [k] = c.leader.chars().collect::<Vec<_>>()[..] {
                    out.push((k, c.label.to_string(), false));
                    if k == 'f' {
                        out.push((PALETTE_KEY, "Commands…".to_string(), false));
                    }
                }
            }
            out.extend(GROUPS.iter().map(|&(k, name)| (k, format!("+{name}"), true)));
        }
        Some(g) => {
            let name = GROUPS.iter().find(|x| x.0 == g).map_or("", |x| x.1);
            for c in COMMANDS.iter().filter(|c| NOTE_LEADER_COMMANDS.contains(&c.id)) {
                if let Some(k) = c.leader.strip_prefix(g).and_then(|r| r.strip_prefix(' ')).and_then(|r| r.chars().next()) {
                    out.push((k, short_label(c.label, name), false));
                }
            }
        }
    }
    out
}

/// The command that leader key `key` runs in `group`.
pub fn leader_command(group: Option<char>, key: char) -> Option<&'static Command> {
    // `SPC T` was the original binding; keep it as an alias for `SPC t`.
    if group.is_none() && key == 'T' {
        return COMMANDS.iter().find(|c| c.id == "new-todo" && NOTE_LEADER_COMMANDS.contains(&c.id));
    }
    // Vim's `=` formats; `SPC =` stays a second binding of `SPC f` for the same command.
    if group.is_none() && key == '=' {
        return COMMANDS.iter().find(|c| c.id == "format-note" && NOTE_LEADER_COMMANDS.contains(&c.id));
    }
    let path = match group {
        Some(g) => format!("{g} {key}"),
        None => key.to_string(),
    };
    COMMANDS.iter().find(|c| NOTE_LEADER_COMMANDS.contains(&c.id) && c.leader == path)
}

/// Only the commands that act on the note or its floating window.
pub(crate) fn floating_leader_item(group: Option<char>, key: char) -> bool {
    matches!(
        (group, key),
        (None, 'v' | 'f' | '=' | ',' | 'Q' | '?')
            | (Some('y'), 'f' | 's' | 'u' | 'r' | 'x' | 'y' | 'p' | 'a')
            | (Some('u'), 'o' | 't' | '+' | '-' | '0' | 'd' | 'l' | 's' | 'v' | 'c')
    )
}

/// `Git: next change` in the Git group is `Next change`.
fn short_label(label: &str, group: &str) -> String {
    let Some(rest) = label.strip_prefix(group).and_then(|r| r.strip_prefix(": ")) else { return label.to_string() };
    let mut chars = rest.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The commands that work on the open file. They do nothing with no file open.
pub(crate) const ON_FILE: &[&str] = &[
    "find-in-file",
    "replace-in-file",
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "all",
    "line",
    "symbols",
    "comment",
    "line-up",
    "line-down",
    "delete-line",
    "indent",
    "outdent",
    "definition",
    "references",
    "hover",
    "rename",
    "actions",
    "format",
    "format-selection",
];

impl Command {
    /// The keys to show for `keymap`, with `leader` for `SPC` and the platform's modifier. The
    /// Neovim keymap shows its own keys, then the leader keys.
    pub fn keys(&self, keymap: Keymap, leader: char, mac: bool) -> String {
        match keymap {
            Keymap::Vim => {
                let spc = if leader == ' ' { "SPC".to_string() } else { leader.to_string() };
                let lead = if self.leader.is_empty() { String::new() } else { format!("{spc} {}", self.leader) };
                [self.vim, lead.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", ")
            }
            Keymap::Classic => {
                let keys = match self.classic.split_once('|') {
                    Some((apple, other)) => {
                        if mac {
                            apple
                        } else {
                            other
                        }
                    }
                    None => self.classic,
                };
                keys.replace("Mod", if mac { "⌘" } else { "Ctrl" }).replace("Alt", if mac { "⌥" } else { "Alt" })
            }
        }
    }
}

impl App {
    /// The keys of palette entry `index` in the active keymap.
    pub fn command_keys(&self, index: usize) -> String {
        COMMANDS.get(index).map(|c| c.keys(self.ed.keymap, self.ed.vim.leader, cfg!(target_os = "macos"))).unwrap_or_default()
    }

    /// Runs a palette or menu command by id.
    pub fn run_command(&mut self, id: &str, tx: &mut Tx) {
        if ON_FILE.contains(&id) && (!self.ed.has_doc() || self.on_settings) {
            if !self.on_settings {
                self.ed.message("no file is open");
            }
            return;
        }
        if let Some(z) = super::view_cmds::Zoom::from_id(id) {
            return self.zoom(z);
        }
        if let Some(op) = super::view_cmds::line_edit_of(id) {
            return self.line_edit(op);
        }
        if let Some(pane) = editor::editor::PaneCmd::from_id(id) {
            return self.ask_pane(pane);
        }
        if let Some(which) = super::tab_menu::CloseTabs::from_id(id) {
            if self.ed.has_doc() && !self.on_settings {
                self.close_tabs(self.ed.active, which, tx);
            }
            return;
        }
        let action = match id {
            "palette" => Action::Palette,
            "find" => Action::FindFile,
            "grep" => Action::GrepProject,
            "find-in-file" | "replace-in-file" => return self.open_find(id == "replace-in-file"),
            "project" => Action::OpenProject,
            "folder" => return self.choose_folder(tx),
            "new" => Action::NewBuffer,
            "new-note" => return self.panda_create_memo(),
            "new-todo" => return self.panda_compose_todo(),
            "trash-note" => return self.panda_trash_active_memo(),
            "rename-note" => return self.panda_prompt_note_title(tx),
            "format-note" => return self.panda_format_note(),
            "pin-note" | "archive-note" => return self.panda_toggle_active_memo_flag(id == "pin-note"),
            "theme=toggle" => return self.panda_queue_ui("toggle-theme"),
            "search-notes" | "capture" | "pop-out-note" | "pin-note-window" | "toggle-todos" => return self.panda_queue_ui(id),
            "preview-note" => return self.panda_queue_ui("preview"),
            "today-journal" => return self.panda_open_today(),
            "show-menus" => {
                self.cfg.ui.show_menus = !self.cfg.ui.show_menus;
                self.config_changed();
                self.write_config();
                return;
            }
            "save" => return self.save_or_ask(tx),
            "save-all" => return self.save_all_or_ask(tx),
            "tree" => Action::ToggleTree,
            "buffers" => Action::PickBuffer,
            "diagnostics" => Action::Diagnostics,
            "git-next" | "git-prev" => return self.jump_sign(id == "git-next"),
            "git-status" => Action::FocusTree,
            "git-blame" => return self.toggle_blame(tx),
            "hover" => Action::Hover,
            "format" | "format-selection" => return self.format_doc(id == "format-selection"),
            "settings" => Action::Settings,
            "setup" => Action::Setup,
            "update" => Action::Update,
            "close" => return self.close_tab(self.ed.active, tx),
            "reopen" => return self.reopen_closed(),
            "next" => Action::NextBuffer,
            "prev" => Action::PrevBuffer,
            "undo" | "redo" => return self.undo_redo(id == "undo"),
            "line" => return self.open_go_to_line(),
            "symbols" => return self.open_symbols(),
            "back" | "forward" => return self.jump_list(id == "forward", tx),
            "copy" => {
                let had_selection = self.selection_chars().is_some();
                self.menu_pick(id, tx);
                if had_selection && self.is_vim() {
                    editor::vim::handle_key(&mut self.ed, editor::editor::KeyInput::plain(editor::editor::KeyCode::Esc));
                }
                return;
            }
            "cut" | "paste" | "all" | "definition" | "references" | "rename" | "actions" => return self.menu_pick(id, tx),
            "wrap" => Action::SetOption("wrap".into(), (!self.cfg.editor.wrap).to_string()),
            "keys" => Action::KeyList(String::new()),
            "website" => return tx.open_url(super::app_menu::WEBSITE),
            "report-issue" => return tx.open_url(super::app_menu::ISSUES),
            "outside" => {
                self.show_outside();
                return;
            }
            "clear-outside" => {
                self.clear_outside(None);
                self.ed.message("change marks cleared");
                return;
            }
            "proposal" => {
                match self.proposals.first().map(|p| p.path.clone()) {
                    Some(p) => self.open_path(p, None),
                    None => self.ed.message("no proposals"),
                }
                return;
            }
            "clear-note" => {
                self.note = None;
                return;
            }
            "quit" => return self.close_requested(tx),
            other => match other.split_once('=') {
                Some((k, v)) => Action::SetOption(k.into(), v.into()),
                None => return,
            },
        };
        self.run_actions(vec![action], tx);
    }

    /// Undo or redo one step, as `u` and `Ctrl r` do. The Neovim keymap goes back to Normal mode.
    fn undo_redo(&mut self, undo: bool) {
        let buf = &mut self.ed.doc_mut().buf;
        let at = if undo { buf.undo() } else { buf.redo() };
        match at {
            Some(at) => {
                if self.ed.keymap == Keymap::Vim {
                    self.ed.mode = Mode::Normal;
                }
                self.ed.doc_mut().view.anchor = None;
                self.ed.set_cursor(at);
                self.edited();
            }
            None => self.ed.message(if undo { "Already at oldest change" } else { "Already at newest change" }),
        }
    }
}
