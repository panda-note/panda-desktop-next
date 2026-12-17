use std::path::PathBuf;

use editor::editor::{KeyCode, KeyInput};

use super::*;
use crate::{app::fx::{Effect, PastedContent, Tx}, config::Config};

#[test]
fn private_image_cache_reuses_bytes_only_for_the_same_instance_and_credentials() {
    let root = tempfile::tempdir().unwrap();
    let resource = Url::parse("https://panda.example/api/v1/resources/a/blob").unwrap();
    let server = "https://panda.example/api/v1";
    let key = cache_file(root.path(), server, &resource, "credential-a");
    cache_image(&key, "image/png", b"image bytes");
    assert_eq!(cached_preview(&key).as_deref(), Some("data:image/png;base64,aW1hZ2UgYnl0ZXM="));
    assert!(cached_preview(&cache_file(root.path(), server, &resource, "credential-b")).is_none());
    assert!(cached_preview(&cache_file(root.path(), "https://panda.example/other/api/v1", &resource, "credential-a")).is_none());
    let other = root.path().join("invalid.image");
    cache_image(&other, "text/html", b"not an image");
    assert!(!other.exists());
}

#[test]
fn system_paste_reads_images_in_a_note_and_discards_a_result_after_switching_notes() {
    let mut app = App::new(Config::default(), PathBuf::from("/p"), false, None);
    app.panda.active = Some(super::super::ActiveMemo { id: "note-a".into(), ..Default::default() });
    app.panda_bind_editor_doc();
    let mut tx = Tx::new();
    app.key(KeyInput { code: KeyCode::Char('v'), ctrl: true, alt: false, shift: false, cmd: true }, &mut tx);
    let then = tx.effects.into_iter().find_map(|effect| match effect {
        Effect::ReadNotePaste(then) => Some(then),
        _ => None,
    }).expect("Ctrl+V reads clipboard image and text formats");
    app.panda.active.as_mut().unwrap().id = "note-b".into();
    app.panda_bind_editor_doc();
    then(&mut app, PastedContent::Text("old note text".into()), &mut Tx::new());
    assert!(app.ed.buf().text().is_empty());
}

