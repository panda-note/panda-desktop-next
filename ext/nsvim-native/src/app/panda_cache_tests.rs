use super::*;

#[test]
fn incremental_sync_keeps_notes_outside_the_current_view() {
    let note = |id: &str, notebook_id: &str| MemoRecord { id: id.into(), notebook_id: notebook_id.into(), ..Default::default() };
    let mut snapshot = Snapshot {
        memos: vec![note("deleted", "inbox"), note("other", "journal")],
        checkpoint: SyncCheckpoint { cursor: 4, sync_epoch: 1, device_id: "test-device".into() },
        ..Default::default()
    };
    snapshot.update(&WorkspaceSync {
        memo_upserts: vec![note("created", "inbox")],
        memo_deletes: vec!["deleted".into()],
        checkpoint: SyncCheckpoint { cursor: 5, ..snapshot.checkpoint.clone() },
        ..Default::default()
    });
    let mut state = PandaState { selected_notebook: Some("inbox".into()), ..Default::default() };
    snapshot.populate(&mut state);
    assert_eq!(state.memos.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["created"]);
    state.selected_notebook = None;
    snapshot.populate(&mut state);
    assert_eq!(state.memos.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["created", "other"]);
    assert_eq!(snapshot.checkpoint.cursor, 5);
}

#[test]
fn acknowledged_renames_survive_cached_view_rebuilds_and_invalidate_an_inflight_sync() {
    let mut snapshot = Snapshot {
        notebooks: vec![NotebookRecord { id: "inbox".into(), name: "Old notebook".into(), ..Default::default() }],
        memos: vec![MemoRecord { id: "memo".into(), title: Some("Old note".into()), notebook_id: "inbox".into(), revision: 4, ..Default::default() }],
        checkpoint: SyncCheckpoint { cursor: 3, sync_epoch: 1, device_id: "device".into() },
        ..Default::default()
    };
    let request_base = snapshot.clone();
    let renamed = ActiveMemo { id: "memo".into(), title: Some("New note".into()), revision: 5, ..Default::default() };
    snapshot.acknowledge_note(&renamed);
    snapshot.acknowledge_notebook(&NotebookRecord { id: "inbox".into(), name: "New notebook".into(), ..Default::default() });
    assert_eq!(snapshot.checkpoint, request_base.checkpoint);
    assert!(!snapshot.same_sync_base(&request_base));
    let mut state = PandaState::default();
    snapshot.populate(&mut state);
    assert_eq!(state.memos[0].title.as_deref(), Some("New note"));
    assert_eq!(state.notebooks[0].name, "New notebook");
    let metadata_only = ActiveMemo { title: Some("Renamed on another device".into()), ..renamed };
    assert!(!snapshot.has_same_revision(&metadata_only));
}

#[test]
fn a_synced_capture_stays_available_in_the_cached_list_and_note_body() {
    let url = format!("https://capture-cache.invalid/{}", super::super::uuid_key());
    let dir = instance_dir(&url);
    let snapshot = Snapshot { url: url.clone(), ..Default::default() };
    write(&dir.join("workspace.json"), &snapshot).unwrap();
    let memo = MemoRecord {
        id: "capture-note".into(),
        title: Some("Untitle".into()),
        excerpt: "Captured offline".into(),
        notebook_id: "inbox".into(),
        revision: 1,
        etag: "capture-v1".into(),
        content_hash: "capture-hash".into(),
        ..Default::default()
    };
    let note = ActiveMemo {
        id: memo.id.clone(),
        notebook_id: memo.notebook_id.clone(),
        title: memo.title.clone(),
        markdown: "Captured offline".into(),
        revision: memo.revision,
        etag: memo.etag.clone(),
        content_hash: memo.content_hash.clone(),
        ..Default::default()
    };

    keep_synced_capture(&url, memo, &note).unwrap();

    let cached = Snapshot::load(&url).unwrap();
    assert_eq!(cached.memos.first().map(|row| row.id.as_str()), Some("capture-note"));
    assert_eq!(read_note(&url, "capture-note").unwrap().markdown, "Captured offline");
    std::fs::remove_dir_all(dir).unwrap();
}
