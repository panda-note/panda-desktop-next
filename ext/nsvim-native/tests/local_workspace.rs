mod common;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use nsvim_native::{Launch, Pending};
use serde_json::json;

#[test]
fn cold_start_reads_saved_notes_and_quick_capture_queues_offline() -> Result<(), String> {
    let dir = common::scratch();
    // This binary runs one test. Its workers and window share this isolated profile.
    unsafe { std::env::set_var("NSVIM_NEXT_HOME", dir.path()) };
    let url = "http://127.0.0.1:1/api/v1";
    let mut key = DefaultHasher::new();
    url.hash(&mut key);
    let cache = dir.path().join("state/panda").join(format!("{:016x}", key.finish()));
    let put = |path: &std::path::Path, value: serde_json::Value| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    };
    put(&dir.path().join("config/server.json"), json!({ "server_urls": [url] }));
    put(&cache.join("workspace.json"), json!({
        "url": url,
        "checkpoint": { "cursor": 4, "sync_epoch": 1, "device_id": "local-test" },
        "notebooks": [{ "id": "inbox", "name": "Inbox", "depth": 0, "sort_order": 0, "memo_count": 1 }],
        "memos": [{ "id": "memo-one", "title": "Saved note", "notebook_id": "inbox", "excerpt": "Available offline",
            "updated_at": "2026-12-05T00:00:00Z", "revision": 1, "etag": "one", "content_hash": "hash" }],
        "todos": []
    }));
    put(&cache.join("notes/memo-one.json"), json!({ "id": "memo-one", "notebook_id": "inbox", "title": "Saved note", "tags": [],
        "markdown": "Body recovered locally", "etag": "one", "revision": 1, "content_hash": "hash" }));
    put(&cache.join("last-note.json"), json!("memo-one"));
    let mut ui = common::engine(Pending {
        launch: Launch { project: Some(dir.path().into()), config: Some(common::CONFIG.into()), files: Vec::new(), first_launch: false },
        config_file: None,
        on_session: None,
    });
    ui.wait_for("text:Saved note")?;
    ui.wait_for("text:Inbox")?;
    ui.wait_for("text:/Body recovered locally/")?;
    ui.press_key("ctrl+shift+space")?;
    ui.wait_for("id:quick-capture-close")?;
    // Quick Capture draws the editor's text area, in Insert mode: the keys type into it, and
    // another key takes the capture. There is no button.
    ui.press_keys(&["w", "r", "i", "t", "e", "space", "o", "f", "f", "l", "i", "n", "e"])?;
    // Escape is the editor's key in a capture: it goes to Normal mode, and the window stays, so
    // the capture is not lost and the keys do not go back to the note behind it.
    ui.press_key("escape")?;
    ui.wait_for("id:quick-capture-close")?;
    ui.wait_for("id:quick-capture-status >> text:NORMAL")?;
    ui.press_key("i")?;
    ui.press_key("ctrl+enter")?;
    ui.wait_until("capture is written to disk", Duration::from_secs(4), |_| {
        std::fs::read_dir(cache.join("captures")).is_ok_and(|mut entries| entries.next().is_some())
    })?;
    ui.wait_for_gone("id:quick-capture-body", Duration::from_secs(4))?;
    assert!(!ui.window_ids()?.iter().any(|id| id == "quick-capture"));
    ui.wait_for("id:panda-status-bar >> text:1 capture waiting to sync")?;
    let saved = std::fs::read_dir(cache.join("captures")).unwrap().next().unwrap().unwrap();
    let capture: serde_json::Value = serde_json::from_slice(&std::fs::read(saved.path()).unwrap()).unwrap();
    assert_eq!(capture["markdown"], "write offline");
    assert!(!capture["id"].as_str().unwrap_or_default().is_empty());
    Ok(())
}
