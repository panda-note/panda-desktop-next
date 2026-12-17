//! Confirm and permanently remove the items currently in one Trash view.

use std::{collections::HashSet, sync::atomic::Ordering, thread};

use super::{CONNECT_GENERATION, PandaApi, TodoRecord, cache, client, runtime};
use crate::{app::{App, panda_menu::{confirmed, destructive_confirm}}, bridge};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum TrashKind {
    Notes,
    Tasks,
}

enum TrashEntry {
    Note(String),
    Task(TodoRecord),
}

impl TrashEntry {
    fn id(&self) -> &str {
        match self {
            Self::Note(id) => id,
            Self::Task(task) => &task.id,
        }
    }

    async fn delete(&self, api: &PandaApi) -> Result<bool, String> {
        match self {
            Self::Note(id) => {
                // The memo delete endpoint accepts active notes too. Confirm the note is still in Trash.
                let rows = api.changed_memos(std::slice::from_ref(id)).await.map_err(|err| err.message)?;
                if !rows.iter().any(|row| row.id == *id && row.is_deleted) { return Ok(false); }
                api.delete_memo(id, true).await.map_err(|err| err.message)?;
            }
            Self::Task(task) => api.delete_todo_with_mode(task, true).await.map_err(|err| err.message)?,
        }
        Ok(true)
    }
}

impl TrashKind {
    async fn entries(self, api: &PandaApi) -> Result<Vec<TrashEntry>, String> {
        match self {
            Self::Notes => api.list_memos(None, None, true).await
                .map(|rows| rows.into_iter().filter(|row| row.is_deleted).map(|row| TrashEntry::Note(row.id)).collect()),
            Self::Tasks => api.list_todos("trash").await
                .map(|rows| rows.into_iter().filter(|row| row.is_deleted).map(TrashEntry::Task).collect()),
        }.map_err(|err| err.message)
    }

    fn name(self, count: usize) -> &'static str {
        match (self, count == 1) {
            (Self::Notes, true) => "note",
            (Self::Notes, false) => "notes",
            (Self::Tasks, true) => "task",
            (Self::Tasks, false) => "tasks",
        }
    }
}

fn confirmed_entries(entries: Vec<TrashEntry>, ids: &HashSet<String>) -> impl Iterator<Item = TrashEntry> {
    entries.into_iter().filter(|entry| ids.contains(entry.id()))
}

impl App {
    pub(in crate::app) fn panda_prepare_empty_trash(&mut self, kind: TrashKind) {
        if self.panda.trash_busy || self.panda.instance_busy { return; }
        let Some(api) = client().lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| self.panda.connected) else { return; };
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        self.panda.trash_busy = true;
        self.panda.status = "Checking Trash…".into();
        thread::spawn(move || {
            let entries = runtime().block_on(kind.entries(&api));
            bridge::update_from_worker(move |app, tx| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation { return; }
                let ids: HashSet<_> = match entries {
                    Ok(entries) => entries.into_iter().map(|entry| entry.id().to_owned()).collect(),
                    Err(message) => {
                        app.panda.trash_busy = false;
                        app.panda.status = message;
                        return;
                    }
                };
                if ids.is_empty() {
                    app.panda.trash_busy = false;
                    app.panda.status = "Trash is already empty".into();
                    return;
                }
                let count = ids.len();
                tx.confirm(destructive_confirm(
                    "Empty Trash",
                    format!("Permanently delete {count} {} in Trash? This cannot be undone.", kind.name(count)),
                    "Empty Trash",
                ), move |app, answer, _| {
                    if CONNECT_GENERATION.load(Ordering::Relaxed) != generation { return; }
                    if confirmed(answer) && app.panda.connected && !app.panda.instance_busy {
                        app.panda_empty_confirmed_trash(kind, ids, api, generation);
                    } else {
                        app.panda.trash_busy = false;
                        app.panda.status = "Connected".into();
                    }
                });
            });
        });
    }

    fn panda_empty_confirmed_trash(&mut self, kind: TrashKind, ids: HashSet<String>, api: PandaApi, generation: u64) {
        self.panda.status = "Emptying Trash…".into();
        thread::spawn(move || {
            let (deleted, failure) = runtime().block_on(async {
                let mut deleted = HashSet::new();
                let mut failure = None;
                match kind.entries(&api).await {
                    Ok(entries) => for entry in confirmed_entries(entries, &ids) {
                        if CONNECT_GENERATION.load(Ordering::Relaxed) != generation { break; }
                        match entry.delete(&api).await {
                            Ok(true) => { deleted.insert(entry.id().to_owned()); }
                            Ok(false) => {}
                            Err(err) => { failure.get_or_insert(err); }
                        }
                    },
                    Err(err) => failure = Some(err),
                }
                (deleted, failure)
            });
            let cache_error = cache::forget_deleted_trash(&api.base_url, kind == TrashKind::Notes, &deleted).err();
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation { return; }
                app.panda.trash_busy = false;
                if !deleted.is_empty() {
                    app.panda.snapshot_edit = app.panda.snapshot_edit.wrapping_add(1);
                    if let Some(snapshot) = &mut app.panda.snapshot {
                        snapshot.forget_trash(kind == TrashKind::Notes, &deleted);
                    }
                    match kind {
                        TrashKind::Notes => {
                            app.panda.list_generation = app.panda.list_generation.wrapping_add(1);
                            app.panda.memos.retain(|note| !deleted.contains(&note.id));
                            if app.panda.active.as_ref().is_some_and(|note| deleted.contains(&note.id)) { app.panda.active = None; }
                        }
                        TrashKind::Tasks => {
                            app.panda.todo_generation = app.panda.todo_generation.wrapping_add(1);
                            app.panda.todos.retain(|task| !deleted.contains(&task.id));
                            if app.panda.selected_todo.as_ref().is_some_and(|id| deleted.contains(id)) { app.panda_clear_todo_selection(); }
                        }
                    }
                    app.panda.loading = false;
                }
                let count = deleted.len();
                let summary = format!("Deleted {count} {} permanently", kind.name(count));
                app.panda.status = match (failure, cache_error) {
                    (Some(error), _) => format!("{summary}. Some items could not be deleted: {error}"),
                    (None, Some(error)) => format!("{summary}. Could not update the offline cache: {error}"),
                    (None, None) if count < ids.len() => format!("{summary}. Items no longer in Trash were skipped."),
                    (None, None) => summary,
                };
            });
        });
    }
}

#[cfg(test)]
#[path = "panda_trash_tests.rs"]
mod tests;
