//! Loads local state before connecting and sends durable captures in the background.

use super::{
    CONNECT_GENERATION, LocalDraft, PROTOCOL_VERSION, PandaApi, apply_workspace_sync, cache, client, draft_path, load_sync_checkpoint,
    runtime, uuid_key,
};
use crate::{app::App, bridge};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use std::{sync::atomic::Ordering, thread};

impl App {
    pub fn panda_load_workspace_at_start(&mut self) {
        let url = self.panda.server_url.clone();
        if url.is_empty() {
            return;
        }
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        thread::spawn(move || {
            let snapshot = cache::Snapshot::load(&url);
            let last_note = snapshot.as_ref().and_then(cache::Snapshot::last_note).map(|note| {
                let draft = read_local_draft(&url, &note.id);
                (note, draft)
            });
            let waiting = cache::queued_captures(&url).len();
            bridge::update_from_worker(move |app, _| {
                if app.panda.server_url != url || app.panda.instance_busy || CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                app.panda.snapshot = snapshot;
                app.panda.captures_waiting = waiting;
                if app.panda_show_cached_view() {
                    app.panda.status = "Loaded from this device".into();
                }
                if app.panda.note_request == 0
                    && let Some((note, draft)) = last_note
                {
                    app.panda_display_memo(note, draft);
                    app.panda_bind_editor_doc();
                }
                app.panda_connect(url, String::new());
            });
        });
    }

    pub(super) fn panda_show_cached_view(&mut self) -> bool {
        let Some(snapshot) = self.panda.snapshot.take() else { return false };
        snapshot.populate(&mut self.panda);
        self.panda.snapshot = Some(snapshot);
        true
    }

    pub fn panda_refresh(&mut self) {
        if self.panda.workspace_syncing || self.panda.instance_busy {
            return;
        }
        let Some(api) = client().lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| self.panda.connected) else {
            if self.panda_show_cached_view() {
                self.panda.status = "Showing notes saved on this device".into();
            }
            return;
        };
        self.panda.workspace_syncing = true;
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        let snapshot_edit = self.panda.snapshot_edit;
        let active_id = self.panda.active.as_ref().map(|note| note.id.clone());
        let dirty = self.panda_has_unsaved_note();
        thread::spawn(move || {
            let result = runtime().block_on(cache::sync(&api, true, active_id.as_deref(), dirty));
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                app.panda.workspace_syncing = false;
                if app.panda.snapshot_edit != snapshot_edit {
                    return;
                }
                match result {
                    Ok((snapshot, mut sync)) => {
                        let same_note = app.panda.active.as_ref().map(|note| &note.id) == active_id.as_ref();
                        let already_current = app.panda.active.as_ref().is_some_and(|note| snapshot.has_same_revision(note));
                        if !same_note || already_current || app.panda.saving {
                            sync.active_remote_changed = false;
                        }
                        let preserve_matches = !app.panda.search.trim().is_empty() || app.panda.trash;
                        let matches = preserve_matches.then(|| app.panda.memos.clone());
                        let trash_tasks = (app.panda.todo_filter == "trash").then(|| app.panda.todos.clone());
                        app.panda.status = "Synced".into();
                        app.panda.snapshot = Some(snapshot);
                        apply_workspace_sync(&mut app.panda, sync);
                        app.panda_show_cached_view();
                        if let Some(matches) = matches {
                            app.panda.memos = matches;
                        }
                        if let Some(tasks) = trash_tasks {
                            app.panda.todos = tasks;
                        }
                        if app.panda.active.is_some() && !app.panda_has_unsaved_note() {
                            app.panda_bind_editor_doc();
                        }
                        app.panda_autosave();
                    }
                    Err(error) => app.panda.status = if app.panda.snapshot.is_some() { format!("Sync paused · {error}") } else { error },
                }
            });
        });
        self.panda_sync_captures();
    }

    pub fn panda_sync_tick(&mut self) {
        if self.panda.connected && !self.panda.loading && !self.panda.saving {
            self.panda_refresh();
        } else if !self.panda.connected && self.panda.retry_connection && !self.panda.instance_busy && !self.panda.server_url.is_empty() {
            self.panda_connect(self.panda.server_url.clone(), String::new());
        }
    }

    pub(super) fn panda_display_memo(&mut self, memo: super::ActiveMemo, recovered: Option<LocalDraft>) {
        self.panda.saved_text = memo.markdown.clone();
        self.panda.saved_title = memo.title.clone().unwrap_or_default();
        let draft = recovered.filter(|draft| draft.markdown != self.panda.saved_text || draft.title != self.panda.saved_title);
        self.panda.draft_markdown = draft.as_ref().map_or_else(|| self.panda.saved_text.clone(), |draft| draft.markdown.clone());
        self.panda.draft_title = draft.as_ref().map_or_else(|| self.panda.saved_title.clone(), |draft| draft.title.clone());
        self.panda.conflict = draft.as_ref().and_then(|draft| draft.base_etag.as_ref()).is_some_and(|etag| etag != &memo.etag);
        self.panda.active = Some(memo);
        self.panda.saving = false;
        self.panda.save_error = None;
        self.panda.local_revision = None;
        if self.panda.conflict {
            self.panda.status = "This note changed on another device. Your local draft is preserved.".into();
        } else if draft.is_some() {
            self.panda.status = "Recovered a local draft".into();
            self.panda_edit();
        }
    }

    pub(in crate::app) fn panda_open_cached_memo(&mut self, memo_id: String, rename: bool) {
        self.panda_sync_from_editor();
        self.panda.note_request = self.panda.note_request.wrapping_add(1);
        self.panda.loading = true;
        let request = self.panda.note_request;
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        let url = self.panda.server_url.clone();
        let api = client().lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| self.panda.connected);
        let pending = self.panda.drafts_pending.get(&memo_id).map(|(_, draft)| draft.clone());
        thread::spawn(move || {
            let draft = pending.or_else(|| read_local_draft(&url, &memo_id));
            let cached = cache::read_note(&url, &memo_id);
            let has_cache = cached.is_some();
            if let Some(memo) = cached {
                cache::remember_note(&url, &memo_id);
                let draft = draft.clone();
                bridge::update_from_worker(move |app, tx| {
                    if CONNECT_GENERATION.load(Ordering::Relaxed) != generation || app.panda.note_request != request {
                        return;
                    }
                    app.panda.loading = false;
                    app.panda_display_memo(memo, draft);
                    app.panda_bind_editor_doc();
                    if rename {
                        app.panda_prompt_note_title(tx);
                    }
                });
            }
            let result = api
                .ok_or_else(|| "This note has not been downloaded yet".to_string())
                .and_then(|api| runtime().block_on(api.open_memo(&memo_id)).map_err(|error| error.message));
            if let Ok(note) = &result {
                let _ = cache::save_note(&url, note);
                if !has_cache {
                    cache::remember_note(&url, &memo_id);
                }
            }
            bridge::update_from_worker(move |app, tx| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation || app.panda.note_request != request {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(memo) => {
                        let open = app.panda.active.as_ref().filter(|active| active.id == memo.id);
                        if has_cache && (app.panda_has_unsaved_note() || app.panda.saving) {
                            if open.is_some_and(|active| active.revision < memo.revision && active.etag != memo.etag) {
                                app.panda.conflict = true;
                                app.panda.status = "This note changed on another device. Your local draft is preserved.".into();
                            }
                            return;
                        }
                        if !has_cache || open.is_some_and(|active| active.revision <= memo.revision) {
                            app.panda_display_memo(memo, if has_cache { None } else { draft });
                            app.panda_bind_editor_doc();
                            if rename && !has_cache {
                                app.panda_prompt_note_title(tx);
                            }
                        }
                    }
                    Err(error) if !has_cache => app.panda.status = error,
                    Err(_) => {}
                }
            });
        });
    }

    pub fn panda_quick_capture(&mut self, markdown: String, reply: tokio::sync::oneshot::Sender<Option<String>>) {
        if markdown.trim().is_empty() || self.panda.server_url.is_empty() {
            let message =
                if markdown.trim().is_empty() { "Write something before capturing" } else { "Set up a Panda Server instance first" };
            let _ = reply.send(Some(message.into()));
            return;
        }
        let url = self.panda.server_url.clone();
        let notebook_id = self.panda.selected_notebook.clone();
        thread::spawn(move || {
            let capture = cache::Capture { id: uuid_key(), markdown, notebook_id, device_id: load_sync_checkpoint(&url).device_id };
            let result = cache::queue_capture(&url, &capture);
            let succeeded = result.is_ok();
            let _ = reply.send(result.err().map(|error| format!("Could not save this capture locally: {error}")));
            if !succeeded {
                return;
            }
            bridge::update_from_worker(move |app, _| {
                if app.panda.server_url == url {
                    app.panda.captures_waiting += 1;
                    app.panda_sync_captures();
                }
            });
        });
    }

    pub(super) fn panda_sync_captures(&mut self) {
        if self.panda.capture_syncing || self.panda.captures_waiting == 0 {
            return;
        }
        let Some(api) = client().lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| self.panda.connected) else { return };
        self.panda.capture_syncing = true;
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        thread::spawn(move || {
            let mut completed = 0;
            let mut error = None;
            for (path, capture) in cache::queued_captures(&api.base_url) {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    break;
                }
                match runtime().block_on(send_capture(&api, &capture)).and_then(|()| std::fs::remove_file(path).map_err(|e| e.to_string()))
                {
                    Ok(()) => completed += 1,
                    Err(message) => {
                        error = Some(message);
                        break;
                    }
                }
            }
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                app.panda.capture_syncing = false;
                app.panda.captures_waiting = app.panda.captures_waiting.saturating_sub(completed);
                if let Some(error) = error {
                    app.panda.status = format!("Capture saved locally · {error}");
                } else if completed > 0 {
                    app.panda_refresh();
                    app.panda_sync_captures();
                }
            });
        });
    }
}

/// Removes the draft on disk for the note that is open, so taking the server's version does
/// not raise the same conflict on the next start. The worker only removes a file whose content
/// still is the draft we read, so a newer edit written meanwhile is never lost.
pub(super) fn clear_local_draft(app: &mut App) {
    let Some(active) = app.panda.active.clone() else { return };
    app.panda.drafts_pending.remove(&active.id);
    if let Some(sender) = &app.panda.draft_worker {
        let _ = sender.send(crate::app::panda_drafts::Job::Discard {
            url: app.panda.server_url.clone(),
            id: active.id,
        });
    }
}

fn read_local_draft(url: &str, id: &str) -> Option<LocalDraft> {
    [draft_path(url, id), draft_path("", id)]
        .into_iter()
        .flatten()
        .find_map(|path| std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()))
}

async fn send_capture(api: &PandaApi, capture: &cache::Capture) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Response {
        results: Vec<Ack>,
    }
    #[derive(Deserialize)]
    struct Ack {
        client_op_id: String,
        ok: bool,
        error_code: Option<String>,
        memo_id: Option<String>,
    }
    let response: Response = api.request(Method::POST, "/sync/push", Some(json!({
        "protocol_version": PROTOCOL_VERSION,
        "device_id": capture.device_id,
        "items": [{ "client_op_id": capture.id, "op": "memo.create", "title": "Untitled", "markdown": capture.markdown, "notebook_id": capture.notebook_id }],
    }))).await.map_err(|error| error.message)?;
    let ack = response.results.into_iter().find(|ack| ack.client_op_id == capture.id).ok_or("No capture acknowledgement")?;
    if !ack.ok {
        return Err(ack.error_code.unwrap_or_else(|| "Capture sync failed".into()));
    }
    let id = ack.memo_id.ok_or("No memo ID in the capture acknowledgement")?;
    let summary = api
        .changed_memos(std::slice::from_ref(&id))
        .await
        .map_err(|error| error.message)?
        .into_iter()
        .next()
        .ok_or("No summary for the synced capture")?;
    let note = api.open_memo(&id).await.map_err(|error| error.message)?;
    cache::keep_synced_capture(&api.base_url, summary, &note).map_err(|error| error.to_string())
}
