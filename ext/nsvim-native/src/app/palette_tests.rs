//! The command palette without a window: how it opens in each keymap, the keys it shows, and
//! the menu items it carries out.

use std::path::PathBuf;

use editor::buffer::Buffer;
use editor::editor::{Doc, KeyCode, KeyInput, Keymap, Mode, VisualKind};

use super::App;
use super::fx::{Effect, Tx};
use super::palette::{COMMANDS, Command, GROUPS, NOTE_LEADER_COMMANDS, PALETTE_KEY, leader_command, leader_menu};
use super::picker::PickKind;
use super::{Overlay, Screen};

fn app(keymap: Keymap) -> App {
    let cfg = toml::from_str("[ipc]\nenabled = false\n").unwrap();
    let mut a = App::new(cfg, PathBuf::from("/project"), false, None);
    a.screen = Screen::Editor;
    a.ed.keymap = keymap;
    a.ed.mode = Mode::Normal;
    a
}

fn with_doc(keymap: Keymap, text: &str) -> App {
    let mut a = app(keymap);
    a.ed.docs.push(Doc::new(Buffer::from_str(text)));
    a.ed.active = 0;
    a
}

fn palette_open(a: &App) -> bool {
    matches!(&a.overlay, Overlay::Pick(p) if p.kind == PickKind::Commands)
}

/// `Ctrl ⇧ P`, as NSH sends it off a Mac: Control sets `cmd` too.
fn ctrl_shift_p() -> KeyInput {
    KeyInput { code: KeyCode::Char('P'), ctrl: true, alt: false, shift: true, cmd: true }
}

fn key(a: &mut App, k: KeyInput) {
    a.key(k, &mut Tx::new());
}

#[test]
fn ctrl_shift_p_toggles_the_palette_in_every_keymap() {
    for keymap in [Keymap::Vim, Keymap::Classic] {
        // With a file open and with none.
        for mut a in [with_doc(keymap, "x\n"), app(keymap)] {
            key(&mut a, ctrl_shift_p());
            assert!(palette_open(&a), "{keymap:?} opens it");
            key(&mut a, ctrl_shift_p());
            assert!(matches!(a.overlay, Overlay::None), "{keymap:?} closes it again");
        }
    }
}

#[test]
fn the_neovim_keymap_opens_the_palette_with_the_leader_and_p() {
    let mut a = with_doc(Keymap::Vim, "x\n");
    key(&mut a, KeyInput::ch(' '));
    assert!(matches!(a.overlay, Overlay::Leader(None)));
    key(&mut a, KeyInput::ch('p'));
    assert!(palette_open(&a), "SPC p");
    a.overlay = Overlay::None;
    // With no file open too.
    let mut a = app(Keymap::Vim);
    key(&mut a, KeyInput::ch(' '));
    key(&mut a, KeyInput::ch('p'));
    assert!(palette_open(&a), "SPC p with no file open");
}

#[test]
fn each_row_shows_the_keys_of_the_active_keymap() {
    let find = COMMANDS.iter().find(|c| c.id == "find").unwrap();
    assert_eq!(find.keys(Keymap::Vim, ' ', false), "SPC f");
    assert_eq!(find.keys(Keymap::Vim, '\\', false), "\\ f");
    assert_eq!(find.keys(Keymap::Classic, ' ', false), "Ctrl P");
    assert_eq!(find.keys(Keymap::Classic, ' ', true), "⌘ P");
    let next = COMMANDS.iter().find(|c| c.id == "next").unwrap();
    assert_eq!(next.keys(Keymap::Classic, ' ', true), "Ctrl Tab", "a real Control key stays Ctrl on a Mac");
    let folder = COMMANDS.iter().find(|c| c.id == "folder").unwrap();
    assert_eq!(folder.keys(Keymap::Vim, ' ', false), "SPC O");
    assert_eq!(folder.keys(Keymap::Classic, ' ', false), "");
    let undo = COMMANDS.iter().find(|c| c.id == "undo").unwrap();
    assert_eq!(undo.keys(Keymap::Vim, ' ', false), "u, SPC y u", "the keymap's own keys, then the leader's");
}

#[test]
fn space_f_formats_the_open_note_with_equals_as_an_alias() {
    for key in ['f', '='] {
        let cmd = leader_command(None, key).unwrap_or_else(|| panic!("SPC {key} is the note formatter"));
        assert_eq!(cmd.id, "format-note", "SPC {key}");
    }
    assert!(NOTE_LEADER_COMMANDS.contains(&"format-note"), "the note menu lists it");
    // `Find file…` owns `SPC f` in the editor keymap, but the note menu never shows it.
    assert!(!NOTE_LEADER_COMMANDS.contains(&"find"), "so the two do not collide in a note");
}

#[test]
fn format_note_rewrites_the_draft_and_the_source_buffer() {
    let mut a = with_doc(Keymap::Vim, "");
    // A test instance keeps the local draft out of the real one's folder.
    a.panda.server_url = "http://format-note.test/panda/api/v1".into();
    a.panda.active = Some(super::panda::ActiveMemo { id: "note-format-test".into(), ..Default::default() });
    a.panda.draft_markdown = "第一段\n\n\n第二段".into();
    a.panda.saved_text = a.panda.draft_markdown.clone();
    a.panda_bind_editor_doc();
    let mut tx = Tx::new();
    a.run_command("format-note", &mut tx);
    assert!(a.panda.draft_markdown.ends_with('\n'), "a trailing newline: {:?}", a.panda.draft_markdown);
    assert!(!a.panda.draft_markdown.contains("\n\n\n"), "one blank line between blocks: {:?}", a.panda.draft_markdown);
    assert_eq!(a.ed.buf().text(), a.panda.draft_markdown, "the Source view shows what a save keeps");
    assert_eq!(a.panda.status, "Formatted");
}

#[test]
fn only_an_explicit_save_formats_the_note() {
    use editor::editor::Action;
    let mut a = with_doc(Keymap::Vim, "");
    a.panda.server_url = "http://format-note.test/panda/api/v1".into();
    a.panda.active = Some(super::panda::ActiveMemo { id: "note-save-test".into(), ..Default::default() });
    a.panda.draft_markdown = "第一段\n\n\n第二段".into();
    a.panda.saved_text = a.panda.draft_markdown.clone();
    a.panda_bind_editor_doc();
    // Autosave keeps the text exactly as typed: rewriting the buffer between keystrokes makes the
    // caret jump and the note impossible to edit.
    a.panda_autosave();
    assert!(a.panda.draft_markdown.contains("\n\n\n"), "autosave must not format: {:?}", a.panda.draft_markdown);
    let mut tx = Tx::new();
    a.run_actions(vec![Action::Save(None)], &mut tx);
    assert!(a.panda.draft_markdown.ends_with('\n'), "a save formats: {:?}", a.panda.draft_markdown);
    assert!(!a.panda.draft_markdown.contains("\n\n\n"), "one blank line between blocks: {:?}", a.panda.draft_markdown);
}

#[test]
fn ids_and_labels_are_unique() {
    for (i, c) in COMMANDS.iter().enumerate() {
        let Command { label, id, .. } = c;
        assert!(COMMANDS[i + 1..].iter().all(|o| o.id != *id && o.label != *label), "{label} ({id}) shows twice");
    }
}

#[test]
fn undo_and_redo_run_from_the_palette() {
    let mut a = with_doc(Keymap::Vim, "abc\n");
    let doc = a.ed.doc_mut();
    doc.buf.begin(Default::default());
    doc.buf.replace(0, 1, "x");
    doc.buf.commit(Default::default());
    let mut tx = Tx::new();
    a.run_command("undo", &mut tx);
    assert_eq!(a.ed.buf().slice(0, 3), "abc");
    a.run_command("redo", &mut tx);
    assert_eq!(a.ed.buf().slice(0, 3), "xbc");
}

#[test]
fn copy_and_select_all_run_from_the_palette_over_the_selection() {
    let mut a = with_doc(Keymap::Vim, "one\ntwo\n");
    let mut tx = Tx::new();
    a.run_command("all", &mut tx);
    assert_eq!(a.ed.mode, Mode::Visual(VisualKind::Line));
    a.run_command("copy", &mut tx);
    assert!(tx.effects.iter().any(|e| matches!(e, Effect::Copy(t) if t.starts_with("one\ntwo"))), "copy puts the lines on the clipboard");
    assert_eq!(a.ed.mode, Mode::Normal);
}

#[test]
fn file_commands_with_no_file_open_say_so() {
    let mut a = app(Keymap::Vim);
    for id in ["undo", "copy", "definition"] {
        a.ed.msg = None;
        a.run_command(id, &mut Tx::new());
        assert!(a.ed.msg.as_ref().is_some_and(|m| m.text == "no file is open"), "{id}");
    }
}

#[test]
fn open_folder_asks_the_system_for_a_folder() {
    let mut a = app(Keymap::Vim);
    let mut tx = Tx::new();
    a.run_command("folder", &mut tx);
    assert!(tx.effects.iter().any(|e| matches!(e, Effect::ChooseFolder(..))));
}

#[test]
fn the_leader_menu_and_the_palette_hold_the_same_commands() {
    // Every palette command has leader keys, and those keys find it.
    for c in COMMANDS.iter().filter(|c| NOTE_LEADER_COMMANDS.contains(&c.id)) {
        let keys: Vec<char> = c.leader.chars().filter(|&k| k != ' ').collect();
        let found = match keys[..] {
            [k] => leader_command(None, k),
            [g, k] => {
                assert!(GROUPS.iter().any(|x| x.0 == g), "{} ({}) is in no group", c.label, c.id);
                leader_command(Some(g), k)
            }
            _ => panic!("{} ({}) has no leader keys", c.label, c.id),
        };
        assert_eq!(found.map(|f| f.id), Some(c.id), "SPC {}", c.leader);
    }
    // Every key the leader menu shows opens a group, opens the palette, or runs a command.
    let mut seen = 0;
    for (k, _, group) in leader_menu(None) {
        if group {
            let items = leader_menu(Some(k));
            assert!(!items.is_empty(), "SPC {k} is an empty group");
            for (key, _, _) in items {
                assert!(leader_command(Some(k), key).is_some(), "SPC {k} {key}");
                seen += 1;
            }
        } else if k != PALETTE_KEY {
            assert!(leader_command(None, k).is_some(), "SPC {k}");
            seen += 1;
        }
    }
    assert_eq!(seen, NOTE_LEADER_COMMANDS.len(), "the menu shows every note command once");
}

#[test]
fn each_leader_menu_has_one_command_per_key() {
    let mut menus = vec![leader_menu(None)];
    menus.extend(GROUPS.iter().map(|g| leader_menu(Some(g.0))));
    for menu in menus {
        for (i, (k, label, _)) in menu.iter().enumerate() {
            assert!(menu[i + 1..].iter().all(|o| o.0 != *k), "{k} ({label}) shows twice");
        }
    }
    assert_eq!(GROUPS, &[('y', "Edit"), ('u', "Note")]);
}

#[test]
fn leader_keys_run_the_palette_commands() {
    let mut a = with_doc(Keymap::Vim, "abc\n");
    let doc = a.ed.doc_mut();
    doc.buf.begin(Default::default());
    doc.buf.replace(0, 1, "x");
    doc.buf.commit(Default::default());
    for k in [' ', 'y', 'u'] {
        key(&mut a, KeyInput::ch(k));
    }
    assert_eq!(a.ed.buf().slice(0, 3), "abc", "SPC y u undoes");
    key(&mut a, KeyInput::ch(' '));
    key(&mut a, KeyInput::ch('?'));
    assert!(matches!(&a.overlay, Overlay::Pick(p) if p.kind == PickKind::Keys), "SPC ?");
}

#[test]
fn spc_j_opens_the_journal_command() {
    assert_eq!(leader_command(None, 'j').map(|command| command.id), Some("today-journal"));
    let mut a = with_doc(Keymap::Vim, "abc\n");
    a.panda.connected = false;
    for ch in [' ', 'j'] {
        key(&mut a, KeyInput::ch(ch));
    }
    assert_eq!(a.panda.ui_command, "instance", "the journal asks for an instance when disconnected");
    assert!(matches!(a.overlay, Overlay::None));
}

#[test]
fn both_cases_of_the_new_todo_leader_open_the_composer() {
    assert_eq!(leader_command(None, 't').map(|c| c.id), Some("new-todo"));
    assert_eq!(leader_command(None, 'T').map(|c| c.id), Some("new-todo"), "the old binding stays an alias");

    for ch in ['t', 'T'] {
        let mut a = with_doc(Keymap::Vim, "abc\n");
        a.panda.connected = true;
        for k in [' ', ch] {
            key(&mut a, KeyInput::ch(k));
        }
        assert!(a.panda.showing_todos, "SPC {ch} opens the task workspace");
        assert_eq!(a.panda.todo_composer_seq, 1, "SPC {ch} asks the composer for focus");
    }
}

#[test]
fn spc_d_trashes_the_open_note() {
    use super::panda::ActiveMemo;

    let mut a = app(Keymap::Vim);
    a.panda.connected = true;
    a.panda.active = Some(ActiveMemo { id: "memo-1".into(), ..Default::default() });
    for ch in [' ', 'd'] {
        key(&mut a, KeyInput::ch(ch));
    }
    assert!(a.panda.loading, "the note was sent to the trash");

    let mut a = app(Keymap::Vim);
    for ch in [' ', 'd'] {
        key(&mut a, KeyInput::ch(ch));
    }
    assert_eq!(a.panda.status, "No note to trash");
}

#[test]
fn spc_tab_toggles_the_note_workspaces() {
    let mut a = app(Keymap::Vim);
    key(&mut a, KeyInput::ch(' '));
    key(&mut a, KeyInput::plain(KeyCode::Tab));
    assert_eq!(a.panda.ui_command, "toggle-todos");
    assert_eq!(a.panda.ui_command_seq, 1);
}

#[test]
fn note_leader_has_rename_pin_archive_and_theme_toggle() {
    assert_eq!(leader_command(None, 'r').map(|c| c.id), Some("rename-note"));
    assert_eq!(leader_command(Some('u'), 'p').map(|c| c.id), Some("pin-note"));
    assert_eq!(leader_command(Some('u'), 'a').map(|c| c.id), Some("archive-note"));
    assert_eq!(leader_command(Some('u'), 'd').map(|c| c.id), Some("theme=toggle"));
    // Explicit dark moved off `u d` so the toggle can take the memorable key.
    assert_eq!(leader_command(Some('u'), 'D').map(|c| c.id), Some("theme=dark"));
}

#[test]
fn spc_u_d_asks_the_front_end_to_flip_the_theme() {
    let mut a = app(Keymap::Vim);
    for k in [' ', 'u', 'd'] {
        key(&mut a, KeyInput::ch(k));
    }
    assert_eq!(a.panda.ui_command, "toggle-theme");
}

#[test]
fn pin_and_archive_need_an_open_note_and_avoid_todos() {
    use super::panda::ActiveMemo;

    // No note open: nothing happens beyond a status hint.
    let mut a = app(Keymap::Vim);
    for k in [' ', 'u', 'p'] {
        key(&mut a, KeyInput::ch(k));
    }
    assert_eq!(a.panda.status, "No note to pin");

    // In the Todos workspace the same key does not touch the note: no status change, no request.
    let mut a = app(Keymap::Vim);
    a.panda.active = Some(ActiveMemo { id: "memo-1".into(), ..Default::default() });
    a.panda.showing_todos = true;
    let before = a.panda.status.clone();
    for k in [' ', 'u', 'a'] {
        key(&mut a, KeyInput::ch(k));
    }
    assert_eq!(a.panda.status, before, "the task workspace has no note to archive");
    assert!(!a.panda.loading, "no archive request was sent");
}
