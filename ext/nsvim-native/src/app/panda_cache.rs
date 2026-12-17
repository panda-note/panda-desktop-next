//! Per-instance workspace, opened notes, and captures waiting to sync.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{ActiveMemo, MemoRecord, NotebookRecord, PandaApi, PandaState, SyncCheckpoint, TodoRecord, WorkspaceSync, load_sync_checkpoint};

static WRITE: Mutex<()> = Mutex::new(());

pub(super) fn instance_dir(url: &str) -> PathBuf {
    let mut hash = DefaultHasher::new();
    url.hash(&mut hash);
    crate::config::state_dir().join("panda").join(format!("{:016x}", hash.finish()))
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn write(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    crate::services::io::write_atomic(path, &serde_json::to_vec(value).map_err(std::io::Error::other)?)
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct Snapshot {
    url: String,
    checkpoint: SyncCheckpoint,
    #[serde(default)]
    local_write: u64,
    notebooks: Vec<NotebookRecord>,
    memos: Vec<MemoRecord>,
    todos: Vec<TodoRecord>,
}

impl Snapshot {
    pub(super) fn load(url: &str) -> Option<Self> {
        read::<Self>(&instance_dir(url).join("workspace.json")).filter(|cache| cache.url == url)
    }

    pub(super) fn last_note(&self) -> Option<ActiveMemo> {
        let id: String = read(&instance_dir(&self.url).join("last-note.json"))?;
        self.memos.iter().any(|row| row.id == id && !row.is_deleted).then(|| read_note(&self.url, &id)).flatten()
    }

    pub(super) fn has_same_revision(&self, note: &ActiveMemo) -> bool {
        self.memos.iter().any(|row| row.id == note.id && row.revision == note.revision
            && row.content_hash == note.content_hash && row.title == note.title && !row.is_deleted)
    }

    fn same_sync_base(&self, previous: &Self) -> bool {
        self.checkpoint == previous.checkpoint && self.local_write == previous.local_write
    }

    pub(super) fn acknowledge_note(&mut self, note: &ActiveMemo) {
        if let Some(row) = self.memos.iter_mut().find(|row| row.id == note.id) && update_note_summary(row, note) {
            self.local_write = self.local_write.wrapping_add(1);
        }
    }

    pub(super) fn acknowledge_notebook(&mut self, notebook: &NotebookRecord) {
        if let Some(row) = self.notebooks.iter_mut().find(|row| row.id == notebook.id) {
            *row = notebook.clone();
            self.local_write = self.local_write.wrapping_add(1);
        }
    }

    pub(super) fn forget_trash(&mut self, notes: bool, ids: &HashSet<String>) {
        if ids.is_empty() { return; }
        if notes {
            self.memos.retain(|row| !(row.is_deleted && ids.contains(&row.id)));
        } else {
            self.todos.retain(|row| !(row.is_deleted && ids.contains(&row.id)));
        }
        self.local_write = self.local_write.wrapping_add(1);
    }

    fn update(&mut self, sync: &WorkspaceSync) {
        if let Some(notebooks) = &sync.notebooks {
            self.notebooks.clone_from(notebooks);
        }
        if let Some(memos) = &sync.memos {
            self.memos.clone_from(memos);
        }
        self.memos.retain(|memo| !sync.memo_deletes.contains(&memo.id));
        for memo in &sync.memo_upserts {
            self.memos.retain(|old| old.id != memo.id);
            self.memos.push(memo.clone());
        }
        self.memos.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));
        if let Some(todos) = &sync.todos {
            self.todos.clone_from(todos);
        }
        for todo in &sync.todo_updates {
            self.todos.retain(|old| old.id != todo.id);
            self.todos.insert(0, todo.clone());
        }
        self.checkpoint = sync.checkpoint.clone();
    }

    pub(super) fn populate(&self, state: &mut PandaState) {
        state.notebooks.clone_from(&self.notebooks);
        let query = state.search.trim().to_lowercase();
        state.memos = self
            .memos
            .iter()
            .filter(|memo| {
                memo.is_deleted == state.trash
                    && state.selected_notebook.as_ref().is_none_or(|id| memo.notebook_id == *id)
                    && state.selected_tag.as_ref().is_none_or(|tag| memo.tags.iter().any(|item| item.eq_ignore_ascii_case(tag)))
                    && (!state.pinned_only || memo.is_pinned)
                    && (!state.archived_only || memo.is_archived)
                    && (query.is_empty()
                        || memo.title.as_ref().is_some_and(|title| title.to_lowercase().contains(&query))
                        || memo.excerpt.to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        state.todos = self.todos.iter().filter(|todo| {
            if state.todo_filter == "trash" { return todo.is_deleted; }
            if todo.is_deleted { return false; }
            match state.todo_filter.as_str() {
                "completed" => todo.status == "completed",
                "inbox" => todo.status != "completed" && todo.due_date.is_none(),
                "today" => todo.status != "completed" && todo.due_date.as_ref().is_some_and(|due| due == &today),
                "upcoming" => todo.status != "completed" && todo.due_date.as_ref().is_some_and(|due| due > &today),
                _ => true,
            }
        }).cloned().collect();
        super::sort_todos_for_display(&mut state.todos, &state.todo_filter);
    }

    pub(super) fn memos_for_search(&self) -> &[MemoRecord] { &self.memos }

    pub(super) fn todos_for_search(&self) -> &[TodoRecord] { &self.todos }
}

pub(super) async fn sync(api: &PandaApi, resume: bool, active_id: Option<&str>, dirty: bool) -> Result<(Snapshot, WorkspaceSync), String> {
    let url = &api.base_url;
    let previous = Snapshot::load(url);
    let mut snapshot = if resume { previous.clone() } else { None }.unwrap_or_else(|| Snapshot {
        url: url.clone(),
        checkpoint: SyncCheckpoint { cursor: 0, sync_epoch: 0, ..load_sync_checkpoint(url) },
        ..Default::default()
    });
    let sync = api.refresh_workspace(snapshot.checkpoint.clone(), active_id, dirty).await.map_err(|error| error.message)?;
    {
        let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        let current = Snapshot::load(url);
        if let Some(current) = current {
            if !previous.as_ref().is_some_and(|previous| current.same_sync_base(previous)) {
                return Ok((current, WorkspaceSync::default()));
            }
            if resume { snapshot = current; }
        }
        let changed = !resume || previous.is_none() || snapshot.checkpoint != sync.checkpoint
            || sync.notebooks.is_some() || sync.memos.is_some() || sync.todos.is_some()
            || !sync.memo_upserts.is_empty() || !sync.memo_deletes.is_empty() || !sync.todo_updates.is_empty();
        if changed {
            snapshot.update(&sync);
            write(&instance_dir(url).join("workspace.json"), &snapshot)
                .map_err(|error| format!("Could not save the workspace locally: {error}"))?;
        }
    }
    if let Some(note) = &sync.active_reload {
        let _ = save_note(url, note);
    }
    Ok((snapshot, sync))
}

pub(super) fn read_note(url: &str, id: &str) -> Option<ActiveMemo> {
    if url.is_empty() || !safe_id(id) { return None; }
    read(&instance_dir(url).join("notes").join(format!("{id}.json")))
}

pub(super) fn remember_note(url: &str, id: &str) {
    if !url.is_empty() && safe_id(id) {
        let _ = write(&instance_dir(url).join("last-note.json"), &id);
    }
}

pub(super) fn save_note(url: &str, note: &ActiveMemo) -> std::io::Result<()> {
    if url.is_empty() || !safe_id(&note.id) { return Err(std::io::Error::other("Invalid local note identifier")); }
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if read_note(url, &note.id).is_some_and(|old| old.revision > note.revision) { return Ok(()); }
    write(&instance_dir(url).join("notes").join(format!("{}.json", note.id)), note)
}

pub(super) fn keep_synced_capture(url: &str, memo: MemoRecord, note: &ActiveMemo) -> std::io::Result<()> {
    save_note(url, note)?;
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut snapshot = Snapshot::load(url).ok_or_else(|| std::io::Error::other("No local workspace"))?;
    if snapshot.memos.iter().any(|row| row.id == memo.id && row.revision >= memo.revision) { return Ok(()); }
    snapshot.memos.retain(|row| row.id != memo.id);
    snapshot.memos.insert(0, memo);
    write(&instance_dir(url).join("workspace.json"), &snapshot)
}

pub(super) fn update_note_summary(row: &mut MemoRecord, note: &ActiveMemo) -> bool {
    if row.revision > note.revision { return false; }
    row.title.clone_from(&note.title);
    row.excerpt = super::memo_excerpt(&note.markdown);
    row.etag.clone_from(&note.etag);
    row.revision = note.revision;
    row.content_hash.clone_from(&note.content_hash);
    true
}

fn update_snapshot(url: &str, edit: impl FnOnce(&mut Snapshot)) -> std::io::Result<()> {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut snapshot) = Snapshot::load(url) {
        let before = snapshot.local_write;
        edit(&mut snapshot);
        if snapshot.local_write != before {
            write(&instance_dir(url).join("workspace.json"), &snapshot)?;
        }
    }
    Ok(())
}

pub(super) fn save_acknowledged_note(url: &str, note: &ActiveMemo) -> std::io::Result<()> {
    save_note(url, note)?;
    update_snapshot(url, |snapshot| snapshot.acknowledge_note(note))
}

pub(super) fn save_renamed_notebook(url: &str, notebook: &NotebookRecord) -> std::io::Result<()> {
    update_snapshot(url, |snapshot| snapshot.acknowledge_notebook(notebook))
}

pub(super) fn forget_deleted_trash(url: &str, notes: bool, ids: &HashSet<String>) -> std::io::Result<()> {
    update_snapshot(url, |snapshot| snapshot.forget_trash(notes, ids))
}

#[derive(Deserialize, Serialize)]
pub(super) struct Capture {
    pub id: String,
    pub markdown: String,
    pub notebook_id: Option<String>,
    pub device_id: String,
}

pub(super) fn queue_capture(url: &str, capture: &Capture) -> std::io::Result<()> {
    write(&instance_dir(url).join("captures").join(format!("{}.json", capture.id)), capture)
}

pub(super) fn queued_captures(url: &str) -> Vec<(PathBuf, Capture)> {
    std::fs::read_dir(instance_dir(url).join("captures")).into_iter().flatten().flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| read(&entry.path()).map(|capture| (entry.path(), capture)))
        .collect()
}

#[cfg(test)]
#[path = "panda_cache_tests.rs"]
mod tests;
