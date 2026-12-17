//! The application menu: the menu bar on macOS, and on Windows and Linux the menus of the
//! window, which nsvim's own title bar hides. The terminal editor has none. So the command
//! palette holds every item. Each item names a palette command by id, so the menu is data that
//! tests can walk, and `app_menu_pick` carries an id out.
//!
//! An item shows the shortcut that runs the same command in the active keymap (`KEYS`), and an
//! item that cannot run now is disabled, as the NSH Design Guides ask. The editor view captures
//! every key, so a shortcut reaches the keymap first and the menu only shows it. A key that the
//! editor does not take (focus elsewhere) chooses the item, which runs the same command.

use std::path::PathBuf;

use super::App;
use super::fx::Tx;

/// An item of the application menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A top-level menu or a submenu.
    Menu(String, Vec<Entry>),
    /// An item: what `app_menu_pick` gets, what it shows, its shortcut as `nsh/keymap` writes
    /// it, and whether it can run now.
    Item {
        id: String,
        label: String,
        key: Option<&'static str>,
        enabled: bool,
    },
    /// An item that turns something on or off, as `Item`, with whether it is on now. The menu
    /// shows a check mark by an item that is on.
    Check {
        id: String,
        label: String,
        key: Option<&'static str>,
        on: bool,
    },
    /// macOS's About NsVim.
    About,
    /// A window item of macOS's Window and View menus: Minimize, Zoom, Enter Full Screen.
    Window(nsh_core::desktop::MenuRole),
    /// The platform's Quit item, which asks first as the close button does.
    Quit,
    /// macOS's Hide: the app's windows hide, and the Dock icon or `⌘ Tab` shows them again.
    /// The label and the shortcut, as `nsh/keymap` writes it (`None`: the platform's `⌘ H`).
    Hide(String, Option<String>),
    /// macOS's Hide Others.
    HideOthers,
    /// macOS's Show All.
    ShowAll,
    Separator,
}

/// The names of the menus, in the order of the menu bar. macOS adds Window before Help.
pub const MENUS: [&str; 6] = ["Panda Note", "File", "Edit", "View", "Go", "Help"];

/// The web site and the issue tracker, for the items of Help.
pub const WEBSITE: &str = "https://huacnlee.github.io/nsvim/";
pub const ISSUES: &str = "https://github.com/huacnlee/nsvim/issues";

/// Which keymaps a shortcut works in.
#[derive(Clone, Copy, PartialEq)]
enum In {
    /// Every keymap, on every platform.
    Every,
    /// The classic keymap, and on macOS the Neovim keymap too, which takes the `⌘` shortcuts as
    /// the classic keymap does (`editor::vim::system`). Off macOS Vim keeps Control.
    Shortcut,
    /// The classic keymap only.
    Classic,
}

/// The shortcut of each palette command that has one: the command, the key on macOS, the key on
/// Windows and Linux, and the keymaps it works in. These are the keys that `app::keys` and the
/// core's keymaps take, and the palette's `classic` column shows.
const KEYS: &[(&str, &str, &str, In)] = &[
    ("new", "mod+n", "mod+n", In::Shortcut),
    ("project", "mod+o", "mod+o", In::Shortcut),
    ("find", "mod+p", "mod+p", In::Shortcut),
    ("save", "mod+s", "mod+s", In::Shortcut),
    ("close", "mod+w", "mod+w", In::Classic),
    ("reopen", "mod+shift+t", "mod+shift+t", In::Every),
    ("settings", "mod+,", "mod+,", In::Shortcut),
    ("undo", "mod+z", "mod+z", In::Shortcut),
    ("redo", "mod+shift+z", "mod+shift+z", In::Shortcut),
    ("cut", "mod+x", "mod+x", In::Shortcut),
    ("copy", "mod+c", "mod+c", In::Shortcut),
    ("paste", "mod+v", "mod+v", In::Shortcut),
    ("all", "mod+a", "mod+a", In::Shortcut),
    ("comment", "mod+/", "mod+/", In::Shortcut),
    ("line-up", "alt+up", "alt+up", In::Every),
    ("line-down", "alt+down", "alt+down", In::Every),
    ("delete-line", "mod+shift+k", "mod+shift+k", In::Shortcut),
    ("indent", "mod+]", "mod+]", In::Shortcut),
    ("outdent", "mod+[", "mod+[", In::Shortcut),
    ("format", "shift+alt+f", "shift+alt+f", In::Classic),
    ("find-in-file", "mod+f", "mod+f", In::Shortcut),
    ("replace-in-file", "mod+alt+f", "mod+alt+f", In::Shortcut),
    ("grep", "mod+shift+f", "mod+shift+f", In::Shortcut),
    ("palette", "mod+shift+p", "mod+shift+p", In::Every),
    ("tree", "mod+b", "mod+b", In::Shortcut),
    ("zoom-in", "mod+=", "mod+=", In::Every),
    ("zoom-out", "mod+-", "mod+-", In::Every),
    ("zoom-reset", "mod+0", "mod+0", In::Every),
    ("next", "ctrl+tab", "ctrl+tab", In::Classic),
    ("prev", "ctrl+shift+tab", "ctrl+shift+tab", In::Classic),
    ("split-right", "mod+\\", "mod+\\", In::Shortcut),
    ("back", "ctrl+-", "ctrl+alt+-", In::Every),
    ("forward", "ctrl+shift+-", "ctrl+shift+-", In::Every),
    ("line", "mod+l", "ctrl+g", In::Shortcut),
    ("symbols", "mod+shift+o", "mod+shift+o", In::Shortcut),
    ("definition", "f12", "f12", In::Classic),
    ("rename", "f2", "f2", In::Every),
    ("actions", "mod+.", "mod+.", In::Shortcut),
    ("keys", "f1", "f1", In::Every),
];

/// The palette command of a menu item's id.
fn command(id: &str) -> &str {
    id.strip_prefix("cmd:").or_else(|| id.strip_prefix("edit:")).unwrap_or(id)
}

/// An item with no shortcut: a recent project, or the note that there are none.
#[allow(dead_code)]
fn plain(id: String, label: String, enabled: bool) -> Entry {
    Entry::Item { id, label, key: None, enabled }
}

/// The id of a recent project's item.
#[allow(dead_code)]
fn recent_id(root: &std::path::Path) -> String {
    format!("recent:{}", root.display())
}

impl App {
    /// The shortcut of macOS's Close Window: `⌘ W` as in every Mac app, unless something in the
    /// window takes it (the classic keymap closes the tab with it, Settings closes itself).
    /// Then `⇧ ⌘ W`, as in VS Code.
    pub fn close_window_key(&self) -> &'static str {
        if self.ed.keymap == editor::editor::Keymap::Vim && !self.on_settings { "mod+w" } else { "mod+shift+w" }
    }

    /// What the menu bar shows that the app's state changes: the keymap, which gives the
    /// shortcuts, whether the items that act on a file can run, and the check marks of View.
    /// The menu bar is made again when it changes.
    pub fn app_menu_state(&self) -> (&'static str, editor::editor::Keymap, bool, bool, bool, bool) {
        (self.close_window_key(), self.ed.keymap, self.ed.has_doc() && !self.on_settings, self.tree.show, self.cfg.editor.wrap, self.blame)
    }

    /// The shortcut of the menu item `id` in the active keymap, as `nsh/keymap` writes it.
    /// `mac` gives the key of macOS.
    pub fn menu_shortcut(&self, id: &str, mac: bool) -> Option<&'static str> {
        let &(_, apple, other, works) = KEYS.iter().find(|k| k.0 == command(id))?;
        let classic = self.ed.keymap == editor::editor::Keymap::Classic;
        let on = match works {
            In::Every => true,
            In::Shortcut => classic || mac,
            In::Classic => classic,
        };
        on.then_some(if mac { apple } else { other })
    }

    /// Whether the menu item `id` can run now: an item that acts on a file needs one, and not
    /// while Settings covers the editor (`run_command` does nothing then).
    pub fn menu_enabled(&self, id: &str) -> bool {
        let cmd = command(id);
        let on_file = super::palette::ON_FILE.contains(&cmd) || matches!(cmd, "save" | "close" | "split-right" | "split-down");
        id != "none" && !(on_file && (!self.ed.has_doc() || self.on_settings))
    }

    fn menu_item(&self, id: &str, label: &str, mac: bool) -> Entry {
        Entry::Item { id: id.to_string(), label: label.to_string(), key: self.menu_shortcut(id, mac), enabled: self.menu_enabled(id) }
    }

    fn menu_check(&self, id: &str, label: &str, on: bool, mac: bool) -> Entry {
        Entry::Check { id: id.to_string(), label: label.to_string(), key: self.menu_shortcut(id, mac), on }
    }

    /// The note-focused menus. `mac` adds the Mac's window items: Hide, Hide Others, Show All,
    /// and Close Window, which hides the app and does not quit it.
    pub fn app_menu(&self, _recent: &[PathBuf], mac: bool) -> Vec<Entry> {
        let mut file = vec![
            self.menu_item("cmd:capture", "Quick Capture…", mac),
            self.menu_item("cmd:new-note", "New Note", mac),
            self.menu_item("cmd:new-todo", "New Todo", mac),
            Entry::Separator,
        ];
        if mac {
            file.push(Entry::Hide("Close Window".into(), Some(self.close_window_key().into())));
        }
        let edit = vec![
            self.menu_item("undo", "Undo", mac),
            self.menu_item("redo", "Redo", mac),
            Entry::Separator,
            self.menu_item("edit:cut", "Cut", mac),
            self.menu_item("edit:copy", "Copy", mac),
            self.menu_item("edit:paste", "Paste", mac),
            self.menu_item("edit:all", "Select All", mac),
            Entry::Separator,
            self.menu_item("cmd:find-in-file", "Find in Note…", mac),
            self.menu_item("cmd:replace-in-file", "Replace in Note…", mac),
        ];
        let view = vec![
            self.menu_item("cmd:preview-note", "Preview Note", mac),
            self.menu_item("cmd:pop-out-note", "Open Note in Floating Window", mac),
            self.menu_item("cmd:pin-note-window", "Pin Note Window", mac),
            Entry::Separator,
            self.menu_item("cmd:zoom-in", "Zoom In", mac),
            self.menu_item("cmd:zoom-out", "Zoom Out", mac),
            self.menu_item("cmd:zoom-reset", "Reset Zoom", mac),
            Entry::Separator,
            self.menu_check("cmd:theme=light", "Light Theme", false, mac),
            self.menu_check("cmd:theme=dark", "Dark Theme", false, mac),
            self.menu_check("cmd:theme=system", "Follow System Theme", false, mac),
        ];
        let go = vec![
            self.menu_item("cmd:search-notes", "Search All Notes…", mac),
            self.menu_item("cmd:today-journal", "Open Today's Journal", mac),
        ];
        let help = vec![self.menu_item("cmd:keys", "Keyboard Shortcuts…", mac)];
        let mut app = vec![
            self.menu_item("cmd:settings", "Settings…", mac),
            self.menu_item("cmd:update", "Check for Updates…", mac),
            Entry::Separator,
        ];
        if mac {
            app.extend([Entry::Hide("Hide Panda Note".into(), None), Entry::HideOthers, Entry::ShowAll, Entry::Separator]);
        }
        app.push(Entry::Quit);
        let mut menus: Vec<Entry> =
            MENUS.iter().zip([app, file, edit, view, go, help]).map(|(name, items)| Entry::Menu(name.to_string(), items)).collect();
        // The Mac's View menu ends with Enter Full Screen, and its Window menu comes before Help.
        // macOS adds the open windows to it.
        if mac {
            use nsh_core::desktop::MenuRole;
            if let Some(Entry::Menu(_, view)) = menus.get_mut(3) {
                view.extend([Entry::Separator, Entry::Window(MenuRole::ToggleFullScreen)]);
            }
            menus.insert(5, Entry::Menu("Window".into(), vec![Entry::Window(MenuRole::Minimize), Entry::Window(MenuRole::Zoom)]));
        }
        // The app menu on macOS; elsewhere a menu named after the app.
        menus
    }

    /// Carries out the menu item `id`. Every item but Open Recent is a palette command.
    pub fn app_menu_pick(&mut self, id: &str, tx: &mut Tx) {
        // A menu is chosen over whatever shows: close a picker or the in-app menu first.
        self.overlay = super::Overlay::None;
        if id == "cmd:palette" {
            return self.open_picker(super::picker::PickKind::Commands);
        }
        if let Some(root) = id.strip_prefix("recent:") {
            return self.open_project(PathBuf::from(root), tx);
        }
        self.run_command(command(id), tx);
    }
}
