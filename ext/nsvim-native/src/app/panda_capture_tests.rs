use std::path::PathBuf;

use editor::editor::{Action, KeyCode, KeyInput};

use super::*;
use crate::app::fx::{Effect, Tx};
use crate::app::panda::ActiveMemo;
use crate::config::Config;

fn app_with_note() -> App {
    let mut app = App::new(Config::default(), PathBuf::from("/p"), false, None);
    app.panda.active = Some(ActiveMemo { id: "note-a".into(), ..Default::default() });
    app.panda.draft_markdown = "note".into();
    app.panda_bind_editor_doc();
    app
}

/// The two windows share one editor, so the buffer a key reaches follows the window that has
/// it: a key in the capture window types a capture, and a key in the note types the note.
#[test]
fn keys_follow_the_window_that_has_them() {
    let mut app = app_with_note();
    let mut tx = Tx::new();
    app.panda_bind_capture();
    app.panda_capture_focus(true);
    app.key(KeyInput::plain(KeyCode::Char('c')), &mut tx);
    assert_eq!(app.panda_capture_text(), "c");
    assert_eq!(app.ed.docs.iter().find(|doc| Some(doc.id) == app.panda.editor_doc_id).map(|doc| doc.buf.text()), Some("note".into()));

    // The note takes the keys back, as it does when the capture window loses the focus.
    app.panda_capture_focus(false);
    app.key(KeyInput::plain(KeyCode::Char('n')), &mut tx);
    assert_eq!(app.panda_capture_text(), "c", "the capture keeps what it had");
    assert!(app.ed.buf().text().contains('n'), "the key typed into the note");
}

/// A new capture starts empty, and closing one leaves the note as it was.
#[test]
fn closing_a_capture_gives_the_note_back() {
    let mut app = app_with_note();
    let mut tx = Tx::new();
    app.panda_bind_capture();
    app.panda_capture_focus(true);
    app.key(KeyInput::plain(KeyCode::Char('c')), &mut tx);
    app.panda_close_capture();
    assert_eq!(app.panda_capture_text(), "");
    assert_eq!(app.ed.buf().text(), "note");
    assert_eq!(app.panda.editor_doc_id, Some(app.ed.doc().id));
}

/// `:wq` in the popped-out note saves it and asks that window to dock; it must not take down
/// the app, which is what a quit in the main window does.
#[test]
fn wq_in_the_popup_docks_instead_of_quitting() {
    let mut app = app_with_note();
    let mut tx = Tx::new();
    app.floating_editor_active = true;
    app.run_actions(vec![Action::Save(None), Action::Quit { force: false }], &mut tx);
    assert_eq!(app.panda.ui_command, "close-popup");
    assert!(!tx.effects.iter().any(|e| matches!(e, Effect::Quit)), "the app stays up");
}

/// `:wq` in Quick Capture submits the capture and closes that window. A plain `:q` only closes.
#[test]
fn quit_in_the_capture_window_closes_the_capture() {
    let mut app = app_with_note();
    let mut tx = Tx::new();
    app.panda_bind_capture();
    app.panda_capture_focus(true);
    app.run_actions(vec![Action::Save(None), Action::Quit { force: false }], &mut tx);
    assert_eq!(app.panda.ui_command, "capture-submit");
    assert!(!tx.effects.iter().any(|e| matches!(e, Effect::Quit)));

    app.run_actions(vec![Action::Quit { force: false }], &mut tx);
    assert_eq!(app.panda.ui_command, "capture-close");
    assert!(!tx.effects.iter().any(|e| matches!(e, Effect::Quit)));
}

/// A `:wq` in the main window keeps its old meaning: close the app.
#[test]
fn wq_in_the_main_window_still_quits() {
    let mut app = app_with_note();
    let mut tx = Tx::new();
    app.run_actions(vec![Action::Save(None), Action::Quit { force: false }], &mut tx);
    // A save formats the note, which changes the draft, so the quit waits for that draft to
    // reach the disk. Once it has, the window closes.
    if !tx.effects.iter().any(|e| matches!(e, Effect::Quit)) {
        let revision = app.panda.draft_revision;
        app.panda_drafts_flushed(revision, Ok(()), &mut tx);
    }
    assert!(tx.effects.iter().any(|e| matches!(e, Effect::Quit)));
}
