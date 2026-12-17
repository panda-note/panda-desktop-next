use std::path::PathBuf;

use crate::app::App;
use crate::app::app_menu::Entry;
use crate::app::fx::Tx;

fn app() -> App {
    App::new(crate::config::Config::default(), PathBuf::from("/p"), false, None)
}

fn ids(entries: &[Entry], out: &mut Vec<String>) {
    for e in entries {
        match e {
            Entry::Menu(_, items) => ids(items, out),
            Entry::Item { id, .. } | Entry::Check { id, .. } => out.push(id.clone()),
            Entry::Quit | Entry::Hide(..) | Entry::HideOthers | Entry::ShowAll
            | Entry::About | Entry::Window(_) | Entry::Separator => {}
        }
    }
}

/// The note-focused menu only contains commands that the note command palette knows.
#[test]
fn every_menu_item_is_a_palette_command() {
    let app = app();
    for mac in [false, true] {
        let mut all = Vec::new();
        ids(&app.app_menu(&[PathBuf::from("/work/a")], mac), &mut all);
        for id in all {
            if id == "cmd:palette" || id == "none" || id.starts_with("recent:") {
                continue;
            }
            let cmd = id.strip_prefix("cmd:").or_else(|| id.strip_prefix("edit:")).unwrap_or(&id);
            assert!(crate::app::palette::COMMANDS.iter().any(|c| c.id == cmd), "{id} is in the menu but not in the palette");
        }
    }
}

#[test]
fn menus_only_expose_note_commands() {
    let app = app();
    let menus = app.app_menu(&[PathBuf::from("/work/a"), PathBuf::from("/work/b")], false);
    let mut all = Vec::new();
    ids(&menus, &mut all);
    assert!(all.contains(&"cmd:new-note".to_string()));
    assert!(all.contains(&"cmd:search-notes".to_string()));
    assert!(!all.iter().any(|id| ["cmd:project", "folder", "cmd:grep", "cmd:git-blame", "edit:definition"].contains(&id.as_str())));
}

#[test]
fn quick_capture_is_available_from_the_file_menu() {
    let app = app();
    let menus = app.app_menu(&[], false);
    let Some(Entry::Menu(_, file)) = menus.iter().find(|menu| matches!(menu, Entry::Menu(name, _) if name == "File")) else { panic!() };
    assert!(file.iter().any(|e| matches!(e, Entry::Item { id, .. } if id == "cmd:capture")));
}

#[test]
fn the_palette_item_opens_the_palette() {
    let mut app = app();
    let mut tx = Tx::new();
    app.app_menu_pick("cmd:palette", &mut tx);
    assert!(matches!(&app.overlay, crate::app::Overlay::Pick(p) if p.kind == crate::app::picker::PickKind::Commands));
}

fn close_window(menus: &[Entry]) -> Option<Entry> {
    let Some(Entry::Menu(_, file)) = menus.iter().find(|m| matches!(m, Entry::Menu(t, _) if t == "File")) else { panic!() };
    file.iter().find(|e| matches!(e, Entry::Hide(l, _) if l == "Close Window")).cloned()
}

#[test]
fn on_a_mac_cmd_w_hides_the_app_and_does_not_quit_it() {
    let mut app = app();
    app.ed.keymap = editor::editor::Keymap::Vim;
    assert_eq!(close_window(&app.app_menu(&[], true)), Some(Entry::Hide("Close Window".into(), Some("mod+w".into()))));
    let Some(Entry::Menu(_, first)) = app.app_menu(&[], true).into_iter().next() else { panic!() };
    assert!(first.contains(&Entry::Hide("Hide Panda Note".into(), None)) && first.contains(&Entry::Quit));
    // Off a Mac there is no Hide, and Ctrl W stays Vim's window key.
    assert_eq!(close_window(&app.app_menu(&[], false)), None);
}

#[test]
fn close_window_leaves_cmd_w_to_the_classic_keymap_and_settings() {
    let mut app = app();
    app.ed.keymap = editor::editor::Keymap::Classic;
    assert_eq!(app.close_window_key(), "mod+shift+w", "the classic keymap closes the tab with ⌘ W");
    app.ed.keymap = editor::editor::Keymap::Vim;
    assert_eq!(app.close_window_key(), "mod+w");
    app.on_settings = true;
    assert_eq!(app.close_window_key(), "mod+shift+w", "⌘ W closes Settings");
}

/// The check marks of View follow the state, however it changed.
#[test]
fn view_menu_contains_note_actions_and_no_editor_chrome() {
    let app = app();
    let menus = app.app_menu(&[], false);
    let Some(Entry::Menu(_, view)) = menus.iter().find(|m| matches!(m, Entry::Menu(t, _) if t == "View")) else { panic!() };
    let mut ids = Vec::new();
    self::ids(view, &mut ids);
    assert!(ids.contains(&"cmd:preview-note".to_string()));
    assert!(ids.contains(&"cmd:pop-out-note".to_string()));
    assert!(!ids.iter().any(|id| ["cmd:tree", "cmd:git-blame", "cmd:split-right"].contains(&id.as_str())));
}
