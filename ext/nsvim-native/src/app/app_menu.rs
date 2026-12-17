//! The application menu: the menu bar on macOS, and on Windows and Linux the menus of the
//! window, which nsvim's own title bar hides. The terminal editor has none. So the command
//! palette holds every item. Each item names a palette command by id, so the menu is data that
//! tests can walk, and `app_menu_pick` carries an id out.

use std::path::PathBuf;

use super::App;
use super::fx::Tx;

/// An item of the application menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A top-level menu or a submenu.
    Menu(String, Vec<Entry>),
    /// An item: what `app_menu_pick` gets, and what it shows.
    Item(String, String),
    /// An item that turns something on or off: the id, the label, and whether it is on now.
    /// The menu shows a check mark by an item that is on.
    Check(String, String, bool),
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

/// The names of the menus, in the order of the menu bar.
pub const MENUS: [&str; 6] = ["Panda Note", "File", "Edit", "View", "Go", "Help"];

fn item(id: &str, label: &str) -> Entry {
    Entry::Item(id.to_string(), label.to_string())
}

impl App {
    /// The shortcut of macOS's Close Window: `⌘ W` as in every Mac app, unless something in the
    /// window takes it (the classic keymap closes the tab with it, Settings closes itself).
    /// Then `⇧ ⌘ W`, as in VS Code.
    pub fn close_window_key(&self) -> &'static str {
        if self.ed.keymap == editor::editor::Keymap::Vim && !self.on_settings { "mod+w" } else { "mod+shift+w" }
    }

    /// The menu changes when the Close Window shortcut changes.
    pub fn app_menu_state(&self) -> &'static str {
        self.close_window_key()
    }

    /// The note-focused menus. `mac` adds the Mac's window items: Hide, Hide Others, Show All,
    /// and Close Window, which hides the app and does not quit it.
    pub fn app_menu(&self, _recent: &[PathBuf], mac: bool) -> Vec<Entry> {
        let mut file = vec![
            item("cmd:capture", "Quick Capture…"),
            item("cmd:new-note", "New Note"),
            item("cmd:new-todo", "New Todo"),
            Entry::Separator,
        ];
        if mac {
            file.push(Entry::Hide("Close Window".into(), Some(self.close_window_key().into())));
        }
        let edit = vec![
            item("undo", "Undo"),
            item("redo", "Redo"),
            Entry::Separator,
            item("edit:cut", "Cut"),
            item("edit:copy", "Copy"),
            item("edit:paste", "Paste"),
            item("edit:all", "Select All"),
            Entry::Separator,
            item("cmd:find-in-file", "Find in Note…"),
            item("cmd:replace-in-file", "Replace in Note…"),
        ];
        let view = vec![
            item("cmd:preview-note", "Preview Note"),
            item("cmd:pop-out-note", "Open Note in Floating Window"),
            item("cmd:pin-note-window", "Pin Note Window"),
            Entry::Separator,
            item("cmd:zoom-in", "Zoom In"),
            item("cmd:zoom-out", "Zoom Out"),
            item("cmd:zoom-reset", "Reset Zoom"),
            Entry::Separator,
            item("cmd:theme=light", "Light Theme"),
            item("cmd:theme=dark", "Dark Theme"),
            item("cmd:theme=system", "Follow System Theme"),
        ];
        let go = vec![item("cmd:search-notes", "Search All Notes…"), item("cmd:today-journal", "Open Today's Journal")];
        let help = vec![item("cmd:keys", "Keyboard Shortcuts…")];
        let mut app = vec![
            item("cmd:settings", "Settings…"),
            item("cmd:update", "Check for Updates…"),
            Entry::Separator,
        ];
        if mac {
            app.extend([Entry::Hide("Hide Panda Note".into(), None), Entry::HideOthers, Entry::ShowAll, Entry::Separator]);
        }
        app.push(Entry::Quit);
        // The app menu on macOS; elsewhere a menu named after the app.
        MENUS.iter().zip([app, file, edit, view, go, help]).map(|(name, items)| Entry::Menu(name.to_string(), items)).collect()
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
        let cmd = id.strip_prefix("cmd:").or_else(|| id.strip_prefix("edit:")).unwrap_or(id);
        self.run_command(cmd, tx);
    }
}
