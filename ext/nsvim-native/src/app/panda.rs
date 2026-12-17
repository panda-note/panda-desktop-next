//! Panda Server connection and note editing state.

#[path = "panda_journal.rs"]
mod journal;
#[path = "panda_todo_editor.rs"]
pub mod todo_editor;
#[path = "panda_trash.rs"]
pub(super) mod trash;

#[path = "panda_cache.rs"]
mod cache;
#[path = "panda_capture.rs"]
mod capture;
#[path = "panda_conflict.rs"]
mod conflict;
#[path = "panda_images.rs"]
mod images;
#[path = "panda_instances.rs"]
pub(crate) mod instances;
#[path = "panda_local.rs"]
mod local;
#[path = "panda_search.rs"]
mod search;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use reqwest::{Client, Method};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::bridge;

static CONNECT_GENERATION: AtomicU64 = AtomicU64::new(0);
static UUID_SEQ: AtomicU64 = AtomicU64::new(0);

const PROTOCOL_VERSION: u32 = 1;

/// Puts `protocol_version` on a JSON object body. The server rejects any write whose body lacks
/// it ("bad json: missing field protocol_version"), so it goes on every request, not only the
/// sync calls that used to spell it out. An explicit value wins, and non-object bodies are left
/// alone because there is nowhere to put it.
fn with_protocol_version(body: serde_json::Value) -> serde_json::Value {
    match body {
        serde_json::Value::Object(mut fields) => {
            fields.entry("protocol_version").or_insert_with(|| serde_json::json!(PROTOCOL_VERSION));
            serde_json::Value::Object(fields)
        }
        other => other,
    }
}

/// Guards against a misbehaving server returning the same cursor forever.
const MAX_SYNC_PAGES: usize = 1000;
const CREDENTIAL_SERVICE: &str = "org.panda-note.desktop-next";

static PROFILE_WRITE: Mutex<()> = Mutex::new(());
static CLIENT: OnceLock<Mutex<Option<PandaApi>>> = OnceLock::new();

fn client() -> &'static Mutex<Option<PandaApi>> {
    CLIENT.get_or_init(|| Mutex::new(None))
}

#[derive(Clone)]
struct PandaApi {
    http: Client,
    base_url: String,
    token: String,
}

#[derive(Debug, Clone)]
struct PandaApiError {
    message: String,
    revision_conflict: bool,
}

impl From<reqwest::Error> for PandaApiError {
    fn from(error: reqwest::Error) -> Self {
        Self { message: error.to_string(), revision_conflict: false }
    }
}

fn page_limit_error(what: &str) -> PandaApiError {
    PandaApiError { message: format!("{what}: too many pages (limit {MAX_SYNC_PAGES})"), revision_conflict: false }
}

fn stalled_cursor_error(what: &str) -> PandaApiError {
    PandaApiError { message: format!("{what}: server repeated the cursor"), revision_conflict: false }
}

/// Advances a u64 cursor one page, rejecting a server that does not move it forward.
fn advance_u64_cursor(what: &str, pages: usize, current: u64, next: u64, has_more: bool) -> Result<(), PandaApiError> {
    if pages >= MAX_SYNC_PAGES {
        return Err(page_limit_error(what));
    }
    if has_more && next <= current {
        return Err(stalled_cursor_error(what));
    }
    Ok(())
}

/// Advances an opaque string cursor one page, rejecting a server that repeats it.
fn advance_str_cursor(what: &str, pages: usize, current: Option<&str>, next: &str, has_more: bool) -> Result<(), PandaApiError> {
    if pages >= MAX_SYNC_PAGES {
        return Err(page_limit_error(what));
    }
    if has_more && current.is_some_and(|c| c == next) {
        return Err(stalled_cursor_error(what));
    }
    Ok(())
}

impl PandaApi {
    fn new(base_url: String, token: String) -> Self {
        let trimmed = base_url.trim().trim_end_matches('/');
        let known_suffix = ["/panda/api/v1", "/panda/v1", "/api/v1"].iter().any(|suffix| trimmed.ends_with(suffix));
        let normalized = if trimmed.is_empty() {
            "http://127.0.0.1:8787/api/v1".to_string()
        } else if known_suffix {
            trimmed.to_string()
        } else {
            format!("{trimmed}/api/v1")
        };
        let http = Client::builder()
            .redirect_policy(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("Panda HTTP client");
        Self { http, base_url: normalized, token }
    }

    async fn request<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<serde_json::Value>) -> Result<T, PandaApiError> {
        let mut request =
            self.http.request(method, format!("{}{path}", self.base_url)).bearer_auth(&self.token).header("Accept", "application/json");
        if let Some(body) = body {
            request = request.json(&with_protocol_version(body));
        }
        let response = request.send().await?;
        let status = response.status();
        let bytes = response.bytes().await?;
        if !status.is_success() {
            let error: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let code = error.get("code").and_then(serde_json::Value::as_str).unwrap_or("");
            let message = error
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_else(|| std::str::from_utf8(&bytes).unwrap_or("Panda Server request failed"));
            return Err(PandaApiError {
                message: format!("{}: {message}", status.as_u16()),
                revision_conflict: code == "revision_conflict",
            });
        }
        if bytes.is_empty() {
            return serde_json::from_str("{}").map_err(|error| PandaApiError { message: error.to_string(), revision_conflict: false });
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| PandaApiError { message: format!("Could not read Panda Server response: {error}"), revision_conflict: false })
    }

    async fn list_notebooks(&self) -> Result<Vec<NotebookRecord>, PandaApiError> {
        let response: Items<NotebookRecord> = self.request(Method::GET, "/notebooks", None).await?;
        Ok(response.items)
    }

    async fn sync_inventory_stamp(&self, device_id: &str) -> Result<SyncInventoryStamp, PandaApiError> {
        self.request(Method::GET, &format!("/sync/inventory?limit=1&device_id={}", encode_query(device_id)), None).await
    }

    async fn sync_changes(&self, mut cursor: u64, device_id: &str) -> Result<SyncDelta, PandaApiError> {
        let mut changes = Vec::new();
        let mut pages = 0usize;
        let (sync_epoch, cursor) = loop {
            let page: SyncPullPage = self
                .request(Method::GET, &format!("/sync/pull?cursor={cursor}&limit=200&device_id={}", encode_query(device_id)), None)
                .await?;
            let next_cursor = page.cursor;
            let epoch = page.sync_epoch;
            changes.extend(page.changes);
            if !page.has_more {
                break (epoch, next_cursor);
            }
            advance_u64_cursor("Sync", pages, cursor, next_cursor, page.has_more)?;
            pages += 1;
            cursor = next_cursor;
        };
        Ok(SyncDelta { cursor, sync_epoch, changes })
    }

    async fn changed_memos(&self, ids: &[String]) -> Result<Vec<MemoRecord>, PandaApiError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let details: Items<MemoDetail> =
            self.request(Method::POST, "/memos/batch-get", Some(serde_json::json!({ "ids": ids, "include_content": false }))).await?;
        Ok(details.items.into_iter().filter_map(|item| item.summary).collect())
    }

    async fn refresh_workspace(
        &self,
        checkpoint: SyncCheckpoint,
        active_memo_id: Option<&str>,
        active_dirty: bool,
    ) -> Result<WorkspaceSync, PandaApiError> {
        let mut full_reload = checkpoint.cursor == 0 || checkpoint.sync_epoch == 0;
        let mut cursor = checkpoint.cursor;
        let mut sync_epoch = checkpoint.sync_epoch;
        if full_reload {
            let baseline = self.sync_inventory_stamp(&checkpoint.device_id).await?;
            cursor = baseline.cursor;
            sync_epoch = baseline.sync_epoch;
        }
        let delta = self.sync_changes(cursor, &checkpoint.device_id).await?;
        let epoch_changed = delta.sync_epoch != sync_epoch;
        if epoch_changed {
            full_reload = true;
        }

        let mut notebooks = None;
        let mut memos = None;
        let mut todos = None;
        let mut memo_ids = Vec::new();
        let mut deleted_memo_ids = Vec::new();
        let mut changed_notebooks = false;
        let mut full_todos = false;
        let mut changed_todos = Vec::new();
        for change in &delta.changes {
            match (change.entity_type.as_str(), change.operation.as_str()) {
                ("memo", "delete") => deleted_memo_ids.push(change.entity_id.clone()),
                ("memo", _) => memo_ids.push(change.entity_id.clone()),
                ("notebook", _) => changed_notebooks = true,
                ("todo", _) => {
                    if let Some(todo) = change.payload_json.as_deref().and_then(|json| serde_json::from_str::<TodoRecord>(json).ok()) {
                        changed_todos.push(todo);
                    } else {
                        full_todos = true;
                    }
                }
                _ => full_reload = true,
            }
        }

        if full_reload {
            // Establish the snapshot boundary before loading the lists. Changes after this
            // cursor are applied below (or remain available for the next refresh).
            if epoch_changed {
                let baseline = self.sync_inventory_stamp(&checkpoint.device_id).await?;
                cursor = baseline.cursor;
                sync_epoch = baseline.sync_epoch;
            }
            notebooks = Some(self.list_notebooks().await?);
            memos = Some(self.list_memos(None, None, false).await?);
            todos = Some(self.list_todos("all").await?);
            let changes = if epoch_changed { self.sync_changes(cursor, &checkpoint.device_id).await? } else { delta.clone() };
            if changes.sync_epoch == sync_epoch {
                let ids = changes
                    .changes
                    .iter()
                    .filter(|c| c.entity_type == "memo" && c.operation != "delete")
                    .map(|c| c.entity_id.clone())
                    .collect::<Vec<_>>();
                let changed = self.changed_memos(&ids).await?;
                if let Some(items) = memos.as_mut() {
                    for id in changes.changes.iter().filter(|c| c.entity_type == "memo").map(|c| &c.entity_id) {
                        items.retain(|memo| &memo.id != id);
                    }
                    items.extend(changed);
                }
                for change in changes.changes.iter().filter(|c| c.entity_type == "todo") {
                    if let (Some(todo), Some(items)) =
                        (change.payload_json.as_deref().and_then(|json| serde_json::from_str::<TodoRecord>(json).ok()), todos.as_mut())
                    {
                        items.retain(|item| item.id != todo.id);
                        items.push(todo);
                    }
                }
                cursor = changes.cursor;
                sync_epoch = changes.sync_epoch;
            } else {
                // Keep the old checkpoint so the next refresh retries the full reload.
                cursor = checkpoint.cursor;
                sync_epoch = checkpoint.sync_epoch;
            }
            let active_remote_changed = active_memo_id.is_some_and(|id| {
                epoch_changed || changes.changes.iter().any(|change| change.entity_type == "memo" && change.entity_id == id)
            });
            let active_deleted = active_memo_id.is_some_and(|id| {
                changes.changes.iter().any(|change| change.entity_type == "memo" && change.entity_id == id && change.operation == "delete")
                    || memos.as_ref().is_some_and(|items| items.iter().any(|memo| memo.id == id && memo.is_deleted))
            });
            let active_reload = if active_remote_changed && !active_dirty && !active_deleted {
                match active_memo_id {
                    Some(id) => Some(self.open_memo(id).await?),
                    None => None,
                }
            } else {
                None
            };
            return Ok(WorkspaceSync {
                notebooks,
                memos,
                todos,
                memo_upserts: Vec::new(),
                memo_deletes: Vec::new(),
                todo_updates: Vec::new(),
                active_reload,
                active_remote_changed,
                active_deleted,
                checkpoint: SyncCheckpoint { cursor, sync_epoch, ..checkpoint },
            });
        }

        if changed_notebooks {
            notebooks = Some(self.list_notebooks().await?);
        }
        let memo_upserts = self.changed_memos(&memo_ids).await?;
        if full_todos {
            todos = Some(self.list_todos("all").await?);
        }
        let active_remote_changed =
            active_memo_id.is_some_and(|id| delta.changes.iter().any(|change| change.entity_type == "memo" && change.entity_id == id));
        let active_deleted = active_memo_id.is_some_and(|id| {
            deleted_memo_ids.iter().any(|deleted| deleted == id) || memo_upserts.iter().any(|memo| memo.id == id && memo.is_deleted)
        });
        let active_reload = if active_remote_changed && !active_dirty && !active_deleted {
            match active_memo_id {
                Some(id) => Some(self.open_memo(id).await?),
                None => None,
            }
        } else {
            None
        };
        Ok(WorkspaceSync {
            notebooks,
            memos,
            todos,
            memo_upserts,
            memo_deletes: deleted_memo_ids,
            todo_updates: changed_todos,
            active_reload,
            active_remote_changed,
            active_deleted,
            checkpoint: SyncCheckpoint { cursor: delta.cursor, sync_epoch: delta.sync_epoch, ..checkpoint },
        })
    }

    async fn create_notebook(&self, name: &str, parent_id: Option<&str>) -> Result<NotebookRecord, PandaApiError> {
        self.request(Method::POST, "/notebooks", Some(serde_json::json!({ "name": name, "parent_id": parent_id }))).await
    }

    async fn rename_notebook(&self, id: &str, name: &str) -> Result<NotebookRecord, PandaApiError> {
        self.request(Method::PATCH, &format!("/notebooks/{id}"), Some(serde_json::json!({ "name": name }))).await
    }

    async fn reorder_notebooks(&self, parent_id: Option<&str>, notebook_ids: &[String]) -> Result<Vec<NotebookRecord>, PandaApiError> {
        let response: Items<NotebookRecord> = self
            .request(Method::POST, "/notebooks/reorder", Some(serde_json::json!({ "parent_id": parent_id, "notebook_ids": notebook_ids })))
            .await?;
        Ok(response.items)
    }

    async fn delete_notebook(&self, id: &str) -> Result<(), PandaApiError> {
        self.request::<serde_json::Value>(Method::DELETE, &format!("/notebooks/{id}"), None).await?;
        Ok(())
    }

    async fn list_memos(&self, notebook_id: Option<&str>, query: Option<&str>, trash: bool) -> Result<Vec<MemoRecord>, PandaApiError> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut url = format!("/memos?limit=200&trash={trash}");
            if let Some(id) = notebook_id {
                url.push_str(&format!("&notebook_id={}", encode_query(id)));
            }
            if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
                url.push_str(&format!("&q={}", encode_query(query.trim())));
            }
            if let Some(next) = &cursor {
                url.push_str(&format!("&cursor={}", encode_query(next)));
            }
            let page: MemoPage = self.request(Method::GET, &url, None).await?;
            all.extend(page.items);
            let Some(next) = page.next_cursor else { return Ok(all) };
            advance_str_cursor("Memos", pages, cursor.as_deref(), &next, true)?;
            pages += 1;
            cursor = Some(next);
        }
    }

    async fn open_memo(&self, id: &str) -> Result<ActiveMemo, PandaApiError> {
        let response: MemoOpenResponse = self
            .request(
                Method::POST,
                &format!("/memos/{id}/open"),
                Some(serde_json::json!({
                    "protocol_version": PROTOCOL_VERSION,
                    "lease_mode": "soft"
                })),
            )
            .await?;
        let summary = response
            .memo
            .summary
            .ok_or_else(|| PandaApiError { message: "Panda Server did not return the note summary".into(), revision_conflict: false })?;
        let content = response.memo.content.and_then(|c| c.body).unwrap_or_default();
        let markdown = if let Some(markdown) = content.get("Markdown").and_then(serde_json::Value::as_str) {
            markdown.to_string()
        } else if let Some(hash) = content.get("ContentRef").and_then(serde_json::Value::as_str) {
            self.content_text(hash).await?
        } else {
            String::new()
        };
        Ok(ActiveMemo {
            id: summary.id,
            notebook_id: summary.notebook_id,
            title: summary.title,
            tags: summary.tags,
            markdown,
            etag: response.etag,
            revision: summary.revision,
            content_hash: summary.content_hash,
            lease_id: response.lease.map(|lease| lease.id),
        })
    }

    async fn content_text(&self, hash: &str) -> Result<String, PandaApiError> {
        let response = self.http.get(format!("{}/contents/{hash}", self.base_url)).bearer_auth(&self.token).send().await?;
        let status = response.status();
        let bytes = response.bytes().await?;
        if !status.is_success() {
            return Err(PandaApiError {
                message: format!("{}: {}", status.as_u16(), String::from_utf8_lossy(&bytes)),
                revision_conflict: false,
            });
        }
        String::from_utf8(bytes.to_vec()).map_err(|error| PandaApiError { message: error.to_string(), revision_conflict: false })
    }

    async fn create_memo(&self, notebook_id: &str, title: &str, markdown: &str) -> Result<ActiveMemo, PandaApiError> {
        let detail: MemoDetail = self
            .request(
                Method::POST,
                "/memos",
                Some(serde_json::json!({
                    "protocol_version": PROTOCOL_VERSION,
                    "notebook_id": notebook_id,
                    "title": title,
                    "markdown": markdown,
                    "tags": []
                })),
            )
            .await?;
        let summary = detail
            .summary
            .ok_or_else(|| PandaApiError { message: "Panda Server did not return the new note".into(), revision_conflict: false })?;
        Ok(ActiveMemo {
            id: summary.id,
            notebook_id: summary.notebook_id,
            title: summary.title,
            tags: summary.tags,
            markdown: markdown.to_string(),
            etag: summary.etag,
            revision: summary.revision,
            content_hash: summary.content_hash,
            lease_id: None,
        })
    }

    async fn save_memo(&self, memo: &ActiveMemo, title: &str, markdown: &str) -> Result<SaveAck, PandaApiError> {
        self.request(
            Method::POST,
            &format!("/memos/{}/save", memo.id),
            Some(serde_json::json!({
                "protocol_version": PROTOCOL_VERSION,
                "if_match_etag": memo.etag,
                "base_revision": memo.revision,
                "base_content_hash": memo.content_hash,
                "idempotency_key": uuid_key(),
                "markdown_full": markdown,
                "lease_id": memo.lease_id,
                "title": title,
                "tags": memo.tags
            })),
        )
        .await
    }

    async fn set_memo_pinned(&self, memo: &MemoRecord, pinned: bool) -> Result<SaveAck, PandaApiError> {
        self.request(
            Method::POST,
            &format!("/memos/{}/save", memo.id),
            Some(serde_json::json!({
                "protocol_version": PROTOCOL_VERSION,
                "if_match_etag": memo.etag,
                "base_revision": memo.revision,
                "base_content_hash": memo.content_hash,
                "idempotency_key": uuid_key(),
                "is_pinned": pinned
            })),
        )
        .await
    }

    async fn set_memo_archived(&self, memo: &MemoRecord, archived: bool) -> Result<SaveAck, PandaApiError> {
        self.request(
            Method::POST,
            &format!("/memos/{}/save", memo.id),
            Some(serde_json::json!({
                "protocol_version": PROTOCOL_VERSION,
                "if_match_etag": memo.etag,
                "base_revision": memo.revision,
                "base_content_hash": memo.content_hash,
                "idempotency_key": uuid_key(),
                "is_archived": archived
            })),
        )
        .await
    }

    async fn set_memo_tags(&self, memo: &ActiveMemo, tags: Vec<String>) -> Result<SaveAck, PandaApiError> {
        self.request(
            Method::POST,
            &format!("/memos/{}/save", memo.id),
            Some(serde_json::json!({
                "protocol_version": PROTOCOL_VERSION,
                "if_match_etag": memo.etag,
                "base_revision": memo.revision,
                "base_content_hash": memo.content_hash,
                "idempotency_key": uuid_key(),
                "tags": tags
            })),
        )
        .await
    }

    async fn delete_memo(&self, id: &str, permanent: bool) -> Result<(), PandaApiError> {
        let response = self
            .http
            .delete(format!("{}/memos/{id}?permanent={permanent}", self.base_url))
            .bearer_auth(&self.token)
            .header("Accept", "application/json")
            .send()
            .await?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(());
        }
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        Err(PandaApiError { message: format!("{}: {body}", status.as_u16()), revision_conflict: false })
    }

    async fn restore_memo(&self, id: &str) -> Result<(), PandaApiError> {
        let _: serde_json::Value = self.request(Method::POST, &format!("/memos/{id}/restore"), None).await?;
        Ok(())
    }

    async fn move_memo(&self, id: &str, notebook_id: &str) -> Result<(), PandaApiError> {
        let _: serde_json::Value = self
            .request(Method::POST, "/memos/batch/move", Some(serde_json::json!({ "memo_ids": [id], "notebook_id": notebook_id })))
            .await?;
        Ok(())
    }

    async fn upload_resource(&self, memo_id: &str, path: &str) -> Result<ResourceRecord, PandaApiError> {
        let path = std::path::Path::new(path);
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| PandaApiError { message: "Choose a file with a valid name".into(), revision_conflict: false })?;
        let bytes = std::fs::read(path)
            .map_err(|error| PandaApiError { message: format!("Could not read attachment: {error}"), revision_conflict: false })?;
        let mime = match path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "pdf" => "application/pdf",
            "md" => "text/markdown",
            "txt" => "text/plain",
            _ => "application/octet-stream",
        };
        self.upload_resource_bytes(memo_id, filename, mime, bytes).await
    }

    async fn upload_resource_bytes(
        &self,
        memo_id: &str,
        filename: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Result<ResourceRecord, PandaApiError> {
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(filename.to_string())
            .mime_str(mime)
            .map_err(|error| PandaApiError { message: error.to_string(), revision_conflict: false })?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let response = self
            .http
            .post(format!("{}/memos/{}/resources", self.base_url, encode_query(memo_id)))
            .bearer_auth(&self.token)
            .multipart(form)
            .send()
            .await?;
        let status = response.status();
        let body = response.bytes().await?;
        if !status.is_success() {
            let message = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|error| error.get("message").and_then(serde_json::Value::as_str).map(str::to_string))
                .unwrap_or_else(|| String::from_utf8_lossy(&body).into_owned());
            return Err(PandaApiError { message: format!("{}: {message}", status.as_u16()), revision_conflict: false });
        }
        serde_json::from_slice(&body)
            .map_err(|error| PandaApiError { message: format!("Could not read attachment response: {error}"), revision_conflict: false })
    }

    async fn list_todos(&self, filter: &str) -> Result<Vec<TodoRecord>, PandaApiError> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut url = format!("/todos?filter={}&limit=200", encode_query(filter));
            if let Some(next) = &cursor {
                url.push_str(&format!("&cursor={}", encode_query(next)));
            }
            let response: TodoPage = self.request(Method::GET, &url, None).await?;
            all.extend(response.items);
            let Some(next) = response.next_cursor else {
                sort_todos_for_display(&mut all, filter);
                return Ok(all);
            };
            advance_str_cursor("Todos", pages, cursor.as_deref(), &next, true)?;
            pages += 1;
            cursor = Some(next);
        }
    }

    async fn create_todo(&self, title: &str) -> Result<TodoRecord, PandaApiError> {
        self.request(Method::POST, "/todos", Some(serde_json::json!({ "title": title }))).await
    }

    async fn update_todo(
        &self,
        todo: &TodoRecord,
        title: &str,
        note: &str,
        due_date: Option<&str>,
        priority: i64,
        linked_memo_id: Option<&str>,
    ) -> Result<TodoRecord, PandaApiError> {
        self.request(
            Method::PATCH,
            &format!("/todos/{}", todo.id),
            Some(serde_json::json!({
                "title": title, "note": note, "status": todo.status, "due_date": due_date,
                "priority": priority, "linked_memo_id": linked_memo_id,
                "base_revision": todo.revision, "if_match_etag": todo.etag
            })),
        )
        .await
    }

    async fn set_todo_completed(&self, todo: &TodoRecord, completed: bool) -> Result<TodoRecord, PandaApiError> {
        self.request(
            Method::POST,
            &format!("/todos/{}/complete", todo.id),
            Some(serde_json::json!({
                "completed": completed,
                "base_revision": todo.revision,
                "if_match_etag": todo.etag
            })),
        )
        .await
    }

    async fn restore_todo(&self, todo: &TodoRecord) -> Result<TodoRecord, PandaApiError> {
        self.request(
            Method::POST,
            &format!("/todos/{}/restore", todo.id),
            Some(serde_json::json!({ "base_revision": todo.revision, "if_match_etag": todo.etag })),
        )
        .await
    }

    async fn delete_todo(&self, todo: &TodoRecord) -> Result<(), PandaApiError> {
        self.delete_todo_with_mode(todo, false).await
    }

    async fn delete_todo_with_mode(&self, todo: &TodoRecord, permanent: bool) -> Result<(), PandaApiError> {
        self.request::<serde_json::Value>(
            Method::DELETE,
            &format!(
                "/todos/{}?base_revision={}&if_match_etag={}&permanent={permanent}",
                encode_query(&todo.id),
                todo.revision,
                encode_query(&todo.etag)
            ),
            None,
        )
        .await?;
        Ok(())
    }
}

fn encode_query(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn uuid_key() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    // Windows clocks can repeat within ~100ns; a per-process counter keeps
    // idempotency keys and device ids unique even for back-to-back calls.
    let seq = UUID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("panda-desktop-next-{}-{now}-{seq:06x}", std::process::id())
}

fn memo_excerpt(markdown: &str) -> String {
    let text = markdown
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.trim_start_matches('#').trim().trim_start_matches("- ").trim_start_matches("> "))
        .collect::<Vec<_>>()
        .join(" ");
    let excerpt: String = text.chars().take(180).collect();
    if text.chars().count() > 180 { format!("{excerpt}…") } else { excerpt }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("Panda API runtime")
}

pub(super) fn draft_path(server: &str, id: &str) -> Option<std::path::PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return None;
    }
    let root = if server.is_empty() { dirs::data_local_dir()?.join("Panda Desktop Next") } else { cache::instance_dir(server) };
    Some(root.join("drafts").join(format!("{id}.json")))
}

fn server_profile_path() -> Option<std::path::PathBuf> {
    let current = crate::config::config_dir().join("server.json");
    if current.exists() || std::env::var_os("NSVIM_NEXT_HOME").is_some() {
        return Some(current);
    }
    let legacy = dirs::config_dir()?.join("Panda Desktop Next").join("server.json");
    Some(if legacy.exists() { legacy } else { current })
}

fn normalize_base_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.ends_with("/api/v1") || url.ends_with("/panda/v1") { url.to_owned() } else { format!("{url}/api/v1") }
}

/// Resolve a blob path from Panda Server behind the configured API prefix.
fn resource_blob_url(base_url: &str, reference: &str) -> Option<reqwest::Url> {
    let base = reqwest::Url::parse(&format!("{}/", base_url.trim_end_matches('/'))).ok()?;
    let resolved = base.join(reference).ok()?;
    if !matches!(resolved.scheme(), "http" | "https") || resolved.origin() != base.origin() {
        return None;
    }
    let suffix = resolved.path().strip_prefix(base.path()).or_else(|| resolved.path().strip_prefix("/api/v1/"))?;
    let id = suffix.strip_prefix("resources/")?.strip_suffix("/blob")?;
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) {
        return None;
    }
    let mut url = base.join(suffix).ok()?;
    url.set_query(resolved.query());
    Some(url)
}

pub(crate) fn has_saved_api_token(url: &str) -> bool {
    load_api_token(url).is_ok_and(|token| token.is_some_and(|value| !value.is_empty()))
}

fn saved_preference(key: &str) -> Option<serde_json::Value> {
    server_profile_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.get("panda_preferences")?.get(key).cloned())
}

fn persist_preference(key: &str, value: serde_json::Value) -> std::io::Result<()> {
    let _guard = PROFILE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = server_profile_path() else { return Ok(()) };
    let parent = path.parent().ok_or_else(|| std::io::Error::other("server profile has no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let mut profile = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if !profile.is_object() {
        profile = serde_json::json!({});
    }
    let object = profile.as_object_mut().expect("object ensured");
    if !object.get("panda_preferences").is_some_and(serde_json::Value::is_object) {
        object.insert("panda_preferences".into(), serde_json::json!({}));
    }
    object
        .get_mut("panda_preferences")
        .expect("preferences ensured")
        .as_object_mut()
        .expect("preferences object")
        .insert(key.into(), value);
    crate::services::io::write_atomic(&path, profile.to_string().as_bytes())
}

fn load_sync_checkpoint(server_url: &str) -> SyncCheckpoint {
    let profile = server_profile_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let saved = profile.get("sync_checkpoints").and_then(|all| all.get(server_url)).cloned();
    let mut checkpoint = saved.and_then(|value| serde_json::from_value::<SyncCheckpoint>(value).ok()).unwrap_or_default();
    if checkpoint.device_id.is_empty() {
        checkpoint.device_id = uuid_key();
        let _ = persist_sync_checkpoint(server_url, &checkpoint);
    }
    checkpoint
}

fn persist_sync_checkpoint(server_url: &str, checkpoint: &SyncCheckpoint) -> std::io::Result<()> {
    let _guard = PROFILE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = server_profile_path() else { return Ok(()) };
    let parent = path.parent().ok_or_else(|| std::io::Error::other("server profile has no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let mut profile = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if !profile.is_object() {
        profile = serde_json::json!({});
    }
    let checkpoints = profile.as_object_mut().expect("object ensured").entry("sync_checkpoints").or_insert_with(|| serde_json::json!({}));
    if !checkpoints.is_object() {
        *checkpoints = serde_json::json!({});
    }
    checkpoints
        .as_object_mut()
        .expect("object ensured")
        .insert(server_url.to_string(), serde_json::to_value(checkpoint).unwrap_or_default());
    crate::services::io::write_atomic(&path, profile.to_string().as_bytes())
}

fn load_api_token(server_url: &str) -> Result<Option<String>, String> {
    let entry = keyring::Entry::new(CREDENTIAL_SERVICE, server_url).map_err(|error| error.to_string())?;
    match entry.get_password() {
        Ok(token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn store_api_token(server_url: &str, token: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(CREDENTIAL_SERVICE, server_url).map_err(|error| error.to_string())?;
    entry.set_password(token).map_err(|error| error.to_string())
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Items<T> {
    items: Vec<T>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct MemoPage {
    items: Vec<MemoRecord>,
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct TodoPage {
    items: Vec<TodoRecord>,
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SyncInventoryStamp {
    cursor: u64,
    sync_epoch: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SyncPullPage {
    cursor: u64,
    sync_epoch: u64,
    changes: Vec<SyncChange>,
    has_more: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SyncChange {
    entity_type: String,
    entity_id: String,
    operation: String,
    payload_json: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct SyncDelta {
    cursor: u64,
    sync_epoch: u64,
    changes: Vec<SyncChange>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
struct SyncCheckpoint {
    device_id: String,
    cursor: u64,
    sync_epoch: u64,
}

#[derive(Debug, Clone, Default)]
struct WorkspaceSync {
    notebooks: Option<Vec<NotebookRecord>>,
    memos: Option<Vec<MemoRecord>>,
    todos: Option<Vec<TodoRecord>>,
    memo_upserts: Vec<MemoRecord>,
    memo_deletes: Vec<String>,
    todo_updates: Vec<TodoRecord>,
    active_reload: Option<ActiveMemo>,
    active_remote_changed: bool,
    active_deleted: bool,
    checkpoint: SyncCheckpoint,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ResourceRecord {
    filename: Option<String>,
    url: String,
    mime_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct TodoRecord {
    pub id: String,
    pub title: String,
    pub note: String,
    pub status: String,
    pub due_date: Option<String>,
    pub priority: i64,
    pub linked_memo_id: Option<String>,
    pub revision: u64,
    pub etag: String,
    pub is_deleted: bool,
}

fn sort_todos_for_display(todos: &mut [TodoRecord], filter: &str) {
    if filter == "all" {
        todos.sort_by_key(|todo| todo.status == "completed");
    }
}

/// Puts the task list back on every open task, for a new task the current filter would hide.
/// The cached workspace already has the tasks, so this rebuilds them in place: asking the server
/// would empty the list and move the selection while the request runs.
fn show_all_open_tasks(state: &mut PandaState) {
    state.todo_filter = "all".into();
    state.todo_generation = state.todo_generation.wrapping_add(1);
    if let Some(snapshot) = state.snapshot.as_ref() {
        let mut all: Vec<_> = snapshot.todos_for_search().iter().filter(|todo| !todo.is_deleted).cloned().collect();
        sort_todos_for_display(&mut all, "all");
        state.todos = all;
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct NotebookRecord {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub slug: Option<String>,
    pub depth: i32,
    pub sort_order: i32,
    pub memo_count: i64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct MemoRecord {
    pub id: String,
    pub title: Option<String>,
    pub excerpt: String,
    pub updated_at: String,
    pub notebook_id: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub revision: u64,
    pub content_hash: String,
    pub etag: String,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_deleted: bool,
}

impl MemoRecord {
    pub fn display_title(&self) -> &str {
        self.title.as_deref().filter(|t| !t.is_empty()).unwrap_or("Untitled")
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct MemoOpenResponse {
    memo: MemoDetail,
    etag: String,
    lease: Option<EditLease>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct MemoDetail {
    summary: Option<MemoRecord>,
    content: Option<MemoContent>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct MemoContent {
    body: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct EditLease {
    id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub(super) struct LocalDraft {
    title: String,
    markdown: String,
    #[serde(default)]
    base_etag: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ActiveMemo {
    pub id: String,
    pub notebook_id: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub markdown: String,
    pub etag: String,
    pub revision: u64,
    pub content_hash: String,
    pub lease_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct SaveAck {
    revision: u64,
    content_hash: String,
    etag: String,
    lease_id: Option<String>,
}

/// A text prompt shown in the app's own window. The system dialog has no text
/// field on Windows, so GUI prompts are drawn as an overlay instead. The
/// answer's callback lives on the Session; this is just what the screen draws.
#[derive(Clone, Debug, Default)]
pub struct UiPrompt {
    pub seq: u64,
    pub title: String,
    pub description: String,
    pub value: String,
    pub confirm_label: String,
    pub cancel_label: String,
}

pub struct PandaState {
    pub confirm_permanent_delete: bool,
    /// Format the note's Markdown with comrak before it is saved. On by default.
    pub auto_format: bool,
    pub journal_folder: String,
    journal_pending: bool,
    pub server_url: String,
    pub server_profiles: Vec<instances::Instance>,
    pub instance_busy: bool,
    pub instance_status: String,
    snapshot: Option<cache::Snapshot>,
    snapshot_edit: u64,
    workspace_syncing: bool,
    capture_syncing: bool,
    pub captures_waiting: usize,
    retry_connection: bool,
    note_request: u64,
    pub connected: bool,
    pub loading: bool,
    pub status: String,
    pub notebooks: Vec<NotebookRecord>,
    pub memos: Vec<MemoRecord>,
    pub list_generation: u64,
    pub selected_notebook: Option<String>,
    pub selected_tag: Option<String>,
    pub pinned_only: bool,
    pub archived_only: bool,
    pub trash: bool,
    pub(super) trash_busy: bool,
    pub search: String,
    search_token: Arc<AtomicU64>,
    pub(crate) global_search: search::GlobalSearch,
    pub todos: Vec<TodoRecord>,
    pub todo_filter: String,
    pub todo_generation: u64,
    pub selected_todo: Option<String>,
    pub todo_draft: todo_editor::TodoDraft,
    todo_drafts: std::collections::HashMap<String, todo_editor::TodoDraft>,
    pub todo_saving: Option<String>,
    pub todo_editor_doc_id: Option<u64>,
    pub showing_todos: bool,
    pub todo_composer_seq: u64,
    pub ui_command: String,
    pub ui_command_seq: u64,
    pub ui_prompt: Option<UiPrompt>,
    /// The vim buffer of the Quick Capture window: a scratch document, so a capture is typed
    /// with the editor's keys and never touches the open note.
    pub capture_doc: Option<u64>,
    pub active: Option<ActiveMemo>,
    pub saved_text: String,
    pub saved_title: String,
    pub draft_title: String,
    pub saving: bool,
    pub conflict: bool,
    pub draft_markdown: String,
    draft_worker: Option<std::sync::mpsc::Sender<super::panda_drafts::Job>>,
    drafts_pending: std::collections::HashMap<String, (u64, LocalDraft)>,
    draft_revision: u64,
    local_revision: Option<u64>,
    pub save_error: Option<String>,
    closing_note: bool,
    close_ready: Option<u64>,
    /// Vim `TextArea` document id for the active memo body (`None` until Source edit binds one).
    pub editor_doc_id: Option<u64>,
    editor_memo_id: Option<String>,
}

impl PandaState {
    pub(crate) fn has_cached_workspace(&self) -> bool {
        self.snapshot.is_some()
    }

    pub(crate) fn syncing(&self) -> bool {
        self.workspace_syncing || self.capture_syncing
    }
}

impl Default for PandaState {
    fn default() -> Self {
        let profiles = instances::saved_instances();
        Self {
            confirm_permanent_delete: saved_preference("confirm_permanent_delete").and_then(|value| value.as_bool()).unwrap_or(true),
            auto_format: saved_preference("auto_format").and_then(|value| value.as_bool()).unwrap_or(true),
            journal_folder: saved_preference("journal_folder")
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_else(|| "Journal".into()),
            journal_pending: false,
            server_url: profiles.first().map(|row| row.url.clone()).unwrap_or_default(),
            server_profiles: profiles,
            instance_busy: false,
            instance_status: String::new(),
            snapshot: None,
            snapshot_edit: 0,
            workspace_syncing: false,
            capture_syncing: false,
            captures_waiting: 0,
            retry_connection: true,
            note_request: 0,
            connected: false,
            loading: false,
            status: "Connect to your Panda Server".into(),
            notebooks: Vec::new(),
            memos: Vec::new(),
            list_generation: 0,
            selected_notebook: None,
            selected_tag: None,
            pinned_only: false,
            archived_only: false,
            trash: false,
            trash_busy: false,
            search: String::new(),
            search_token: Default::default(),
            global_search: Default::default(),
            todos: Vec::new(),
            todo_filter: "all".into(),
            todo_generation: 0,
            selected_todo: None,
            todo_draft: Default::default(),
            todo_drafts: Default::default(),
            todo_saving: None,
            todo_editor_doc_id: None,
            showing_todos: false,
            todo_composer_seq: 0,
            ui_command: String::new(),
            ui_command_seq: 0,
            ui_prompt: None,
            capture_doc: None,
            active: None,
            saved_text: String::new(),
            saved_title: String::new(),
            draft_title: String::new(),
            saving: false,
            conflict: false,
            draft_markdown: String::new(),
            draft_worker: None,
            drafts_pending: Default::default(),
            draft_revision: 0,
            local_revision: None,
            save_error: None,
            closing_note: false,
            close_ready: None,
            editor_doc_id: None,
            editor_memo_id: None,
        }
    }
}

fn apply_workspace_sync(state: &mut PandaState, sync: WorkspaceSync) {
    let active_changed = sync.active_remote_changed;
    let active_deleted = sync.active_deleted;
    let active_reload = sync.active_reload;
    let draft_is_dirty = state.draft_markdown != state.saved_text || state.draft_title != state.saved_title;

    if let Some(notebooks) = sync.notebooks {
        state.notebooks = notebooks;
    }
    if let Some(memos) = sync.memos {
        state.memos = memos;
    }
    for id in sync.memo_deletes {
        state.memos.retain(|memo| memo.id != id);
    }
    for memo in sync.memo_upserts {
        state.memos.retain(|item| item.id != memo.id);
        state.memos.push(memo);
    }
    if let Some(todos) = sync.todos {
        state.todos = todos;
    }
    for todo in sync.todo_updates {
        if let Some(item) = state.todos.iter_mut().find(|item| item.id == todo.id) {
            *item = todo;
        } else {
            state.todos.insert(0, todo);
        }
    }
    sort_todos_for_display(&mut state.todos, &state.todo_filter);
    state.memos.retain(|memo| {
        (!memo.is_deleted || state.trash)
            && (!state.trash || memo.is_deleted)
            && state.selected_notebook.as_ref().is_none_or(|id| &memo.notebook_id == id)
            && state.selected_tag.as_ref().is_none_or(|tag| memo.tags.iter().any(|item| item.eq_ignore_ascii_case(tag)))
            && (!state.pinned_only || memo.is_pinned)
            && (!state.archived_only || memo.is_archived)
            && (state.search.trim().is_empty()
                || memo.title.as_deref().is_some_and(|title| title.to_lowercase().contains(&state.search.to_lowercase()))
                || memo.excerpt.to_lowercase().contains(&state.search.to_lowercase()))
    });
    if active_changed {
        if draft_is_dirty {
            state.conflict = true;
            state.status = "This note changed on another device; your local draft is preserved".into();
        } else if active_deleted {
            state.active = None;
            state.saved_text.clear();
            state.saved_title.clear();
            state.draft_markdown.clear();
            state.draft_title.clear();
            state.status = "This note was deleted on another device".into();
        } else if let Some(active) = active_reload {
            state.saved_text = active.markdown.clone();
            state.saved_title = active.title.clone().unwrap_or_default();
            state.draft_markdown = state.saved_text.clone();
            state.draft_title = state.saved_title.clone();
            state.active = Some(active);
            state.conflict = false;
            state.status = "Loaded the latest version of this note".into();
        } else {
            state.status = "This note changed remotely but could not be reloaded".into();
        }
    }
}

impl super::App {
    pub fn panda_set_confirm_permanent_delete(&mut self, enabled: bool) {
        self.panda.confirm_permanent_delete = enabled;
        if let Err(error) = persist_preference("confirm_permanent_delete", enabled.into()) {
            self.panda.status = format!("Could not save Panda preferences: {error}");
        }
    }

    pub fn panda_set_auto_format(&mut self, enabled: bool) {
        self.panda.auto_format = enabled;
        if let Err(error) = persist_preference("auto_format", enabled.into()) {
            self.panda.status = format!("Could not save Panda preferences: {error}");
        }
    }

    /// Put formatted Markdown in the draft and in the Source buffer, so the editor shows what a
    /// save will send.
    fn panda_apply_format(&mut self, formatted: String) {
        self.panda.draft_markdown.clone_from(&formatted);
        if let Some(doc) = self.ed.docs.iter_mut().find(|doc| Some(doc.id) == self.panda.editor_doc_id) {
            doc.buf.recover(&formatted);
        }
    }

    /// Run the CommonMark formatter on the draft and keep the Source buffer in step with it.
    /// Only a save the user asked for calls this: formatting on every autosave would rewrite the
    /// buffer under the caret while the note is being typed.
    /// Whether the text changed, so the caller can keep the formatted result on this device.
    pub(super) fn panda_format_draft(&mut self) -> bool {
        if !self.panda.auto_format {
            return false;
        }
        let formatted = super::panda_format::format_markdown(&self.panda.draft_markdown);
        if formatted == self.panda.draft_markdown {
            return false;
        }
        self.panda_apply_format(formatted);
        true
    }

    /// `SPC =`: format the active note now, whether or not auto-format is on. The draft is
    /// rewritten on this device even when the workspace is offline; a connected workspace saves
    /// the result next.
    pub fn panda_format_note(&mut self) {
        self.panda_format_note_impl(true);
    }

    fn panda_format_note_impl(&mut self, announce: bool) {
        if self.panda.active.is_none() || self.panda.trash || self.panda.showing_todos {
            return;
        }
        self.panda_sync_from_editor();
        let before = self.panda.draft_markdown.clone();
        let formatted = super::panda_format::format_markdown(&before);
        if formatted == before {
            if announce {
                self.panda.status = "Already formatted".into();
            }
            return;
        }
        self.panda_apply_format(formatted);
        self.panda_edit();
        self.panda.status = "Formatted".into();
    }

    pub fn panda_set_markdown(&mut self, markdown: String) {
        self.panda.draft_markdown = markdown;
        self.panda_edit();
    }

    pub fn panda_set_title(&mut self, title: String) {
        if self.panda.draft_title == title {
            return;
        }
        self.panda.draft_title = title;
        self.panda_edit();
    }

    /// Open or refresh the vim buffer that backs the active memo's Markdown (Source mode).
    pub fn panda_bind_editor_doc(&mut self) {
        if self.panda.showing_todos {
            return;
        }
        let Some(active) = &self.panda.active else { return };
        // A note has no file of its own: this name only says how to colour it. Markdown's
        // headings, links, emphasis and code get their colours from it.
        let syntax = format!("note-{}.md", active.id);
        self.panda.editor_memo_id = Some(active.id.clone());
        let text = self.panda.draft_markdown.clone();
        if let Some(id) = self.panda.editor_doc_id {
            if let Some(i) = self.ed.docs.iter().position(|doc| doc.id == id) {
                if self.ed.docs[i].buf.text() != text {
                    self.ed.docs[i].buf.recover(&text);
                }
                self.ed.active = i;
                self.apply_doc_opts();
                return;
            }
            self.panda.editor_doc_id = None;
        }

        let buf = editor::buffer::Buffer::from_str(&text).with_syntax(syntax);
        let doc = editor::editor::Doc::new(buf);
        self.panda.editor_doc_id = Some(doc.id);
        self.ed.docs.push(doc);
        self.ed.active = self.ed.docs.len() - 1;
        self.apply_doc_opts();
    }

    /// Push vim buffer edits into the Panda draft (and debounced save).
    pub fn panda_sync_from_editor(&mut self) {
        if self.is_todo_doc(self.ed.active) {
            self.panda_sync_todo_editor();
            return;
        }
        if !self.ed.has_doc() || self.panda.active.as_ref().is_none_or(|memo| Some(&memo.id) != self.panda.editor_memo_id.as_ref()) {
            return;
        }
        let Some(id) = self.panda.editor_doc_id else { return };
        if self.ed.doc().id != id {
            return;
        }
        let text = self.ed.buf().text();
        if text == self.panda.draft_markdown {
            return;
        }
        self.panda.draft_markdown = text;
        self.panda_edit();
    }

    pub(crate) fn is_panda_doc(&self, index: usize) -> bool {
        self.ed.docs.get(index).is_some_and(|doc| Some(doc.id) == self.panda.editor_doc_id)
    }

    /// Fetch an attachment/image URL with the connected API token as a `data:` URL for TextView.
    pub fn panda_filter_notebook(&mut self, notebook_id: Option<String>) {
        self.panda.selected_notebook = notebook_id.clone();
        self.panda.selected_tag = None;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.trash = false;
        if client().lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            self.panda.loading = false;
            self.panda.status = "Connect to Panda Server first".into();
            return;
        }
        self.panda.loading = true;
        self.panda.list_generation += 1;
        let generation = self.panda.list_generation;
        let query = self.panda.search.clone();
        thread::spawn(move || {
            let result =
                client().lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| {
                        runtime()
                            .block_on(async { api.list_memos(notebook_id.as_deref(), Some(&query), false).await.map_err(|e| e.message) })
                    },
                );
            bridge::update_from_worker(move |app, _| {
                if app.panda.list_generation != generation {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(memos) => {
                        app.panda.memos = memos;
                        app.panda.status = "Connected".into();
                    }
                    Err(error) => app.panda.status = error,
                }
            });
        });
    }

    pub fn panda_create_notebook(&mut self, raw_name: String, parent_id: String) {
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            return;
        }
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.create_notebook(&name, (!parent_id.is_empty()).then_some(parent_id.as_str()))));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(notebook) => {
                        app.panda.notebooks.push(notebook);
                        app.panda.status = "Notebook created".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_rename_notebook(&mut self, notebook_id: String, raw_name: String) {
        let name = raw_name.trim().to_string();
        if notebook_id.is_empty() || name.is_empty() {
            return;
        }
        let server = self.panda.server_url.clone();
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .filter(|api| api.base_url == server)
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.rename_notebook(&notebook_id, &name)));
            if let Ok(notebook) = &result {
                let _ = cache::save_renamed_notebook(&server, notebook);
            }
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(notebook) => {
                        app.panda.snapshot_edit = app.panda.snapshot_edit.wrapping_add(1);
                        if let Some(snapshot) = &mut app.panda.snapshot {
                            snapshot.acknowledge_notebook(&notebook);
                        }
                        if let Some(item) = app.panda.notebooks.iter_mut().find(|item| item.id == notebook_id) {
                            *item = notebook;
                        }
                        app.panda.status = "Notebook renamed".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_move_notebook(&mut self, notebook_id: String, direction: i32) {
        if direction == 0 {
            return;
        }
        let Some(notebook) = self.panda.notebooks.iter().find(|item| item.id == notebook_id) else { return };
        let parent_id = notebook.parent_id.clone();
        let mut siblings = self.panda.notebooks.iter().filter(|item| item.parent_id == parent_id).cloned().collect::<Vec<_>>();
        siblings.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.name.cmp(&b.name)));
        let Some(index) = siblings.iter().position(|item| item.id == notebook_id) else { return };
        let target = if direction < 0 { index.checked_sub(1) } else { (index + 1 < siblings.len()).then_some(index + 1) };
        let Some(target) = target else { return };
        siblings.swap(index, target);
        let ids = siblings.into_iter().map(|item| item.id).collect::<Vec<_>>();
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.reorder_notebooks(parent_id.as_deref(), &ids)));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(notebooks) => {
                        app.panda.notebooks = notebooks;
                        app.panda.status = "Notebook order updated".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_delete_notebook(&mut self, notebook_id: String) {
        let id = notebook_id;
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_notebook(&id)));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(()) => {
                        app.panda.notebooks.retain(|notebook| notebook.id != id);
                        if app.panda.selected_notebook.as_deref() == Some(&id) {
                            app.panda.selected_notebook = None;
                        }
                        app.panda.status = "Notebook deleted".into();
                        app.panda_refresh();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_filter_tag(&mut self, tag: Option<String>) {
        self.panda.selected_tag = tag;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.selected_notebook = None;
        self.panda_refresh();
    }

    pub fn panda_show_pinned(&mut self, show: bool) {
        self.panda.pinned_only = show;
        self.panda.selected_tag = None;
        self.panda.archived_only = false;
        self.panda.trash = false;
        self.panda.selected_notebook = None;
        self.panda_refresh();
    }

    pub fn panda_show_archived(&mut self, show: bool) {
        self.panda.archived_only = show;
        self.panda.pinned_only = false;
        self.panda.selected_tag = None;
        self.panda.selected_notebook = None;
        self.panda.trash = false;
        self.panda_refresh();
    }

    pub fn panda_show_trash(&mut self, show: bool) {
        self.panda.trash = show;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.selected_tag = None;
        self.panda.selected_notebook = None;
        self.panda.active = None;
        self.panda.loading = true;
        self.panda.list_generation += 1;
        let generation = self.panda.list_generation;
        let query = self.panda.search.clone();
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| "Connect to Panda Server first".to_string())
                .and_then(|api| runtime().block_on(async { api.list_memos(None, Some(&query), show).await.map_err(|e| e.message) }));
            bridge::update_from_worker(move |app, _| {
                if app.panda.list_generation != generation {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(memos) => {
                        app.panda.memos = memos;
                        app.panda.status = if show { "Trash" } else { "Connected" }.into();
                    }
                    Err(error) => app.panda.status = error,
                }
            });
        });
    }

    pub fn panda_update_tags(&mut self, raw_tags: String) {
        let Some(active) = self.panda.active.clone() else { return };
        let tags: Vec<String> = raw_tags
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_string)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_memo_tags(&active, tags.clone())));
            bridge::update_from_worker(move |app, _| match result {
                Ok(ack) => {
                    if let Some(memo) = app.panda.active.as_mut().filter(|memo| memo.id == active.id) {
                        memo.tags = tags.clone();
                        memo.etag = ack.etag.clone();
                        memo.revision = ack.revision;
                        memo.content_hash = ack.content_hash.clone();
                    }
                    if let Some(memo) = app.panda.memos.iter_mut().find(|memo| memo.id == active.id) {
                        memo.tags = tags;
                        memo.etag = ack.etag;
                        memo.revision = ack.revision;
                        memo.content_hash = ack.content_hash;
                    }
                    app.panda.status = "Tags saved".into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    /// `SPC d` moves the note that is open to the server trash. The task list and the trash view
    /// have their own delete commands, so they keep their keys.
    pub fn panda_trash_active_memo(&mut self) {
        if self.panda.showing_todos || self.panda.trash {
            return;
        }
        let Some(id) = self.panda.active.as_ref().map(|memo| memo.id.clone()) else {
            self.panda.status = "No note to trash".into();
            return;
        };
        self.panda_trash_memo(id);
    }

    /// Pin or archive the note open in the workspace, the same way the note's context menu
    /// does. Todos and the trash have no note to flag.
    pub fn panda_toggle_active_memo_flag(&mut self, pin: bool) {
        if self.panda.showing_todos || self.panda.trash {
            return;
        }
        let Some(id) = self.panda.active.as_ref().map(|memo| memo.id.clone()) else {
            self.panda.status = if pin { "No note to pin" } else { "No note to archive" }.into();
            return;
        };
        if pin {
            self.panda_toggle_pin(id);
        } else {
            self.panda_toggle_archive(id);
        }
    }

    pub fn panda_trash_memo(&mut self, memo_id: String) {
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_memo(&memo_id, false)));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(()) => {
                        app.panda.memos.retain(|memo| memo.id != memo_id);
                        if app.panda.active.as_ref().is_some_and(|memo| memo.id == memo_id) {
                            app.panda.active = None;
                        }
                        app.panda.status = "Moved to trash".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_delete_memo_permanently(&mut self, memo_id: String) {
        if self.panda.trash_busy {
            return;
        }
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_memo(&memo_id, true)));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(()) => {
                        app.panda.memos.retain(|memo| memo.id != memo_id);
                        if app.panda.active.as_ref().is_some_and(|memo| memo.id == memo_id) {
                            app.panda.active = None;
                        }
                        app.panda.status = "Note permanently deleted".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_restore_memo(&mut self, memo_id: String) {
        if self.panda.trash_busy {
            return;
        }
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.restore_memo(&memo_id)));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(()) => {
                        app.panda.memos.retain(|memo| memo.id != memo_id);
                        app.panda.status = "Note restored".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_move_memo(&mut self, notebook_id: String) {
        let Some(memo) = self.panda.active.clone() else { return };
        if memo.notebook_id == notebook_id {
            return;
        }
        self.panda_move_memo_by_id(memo.id, notebook_id);
    }

    pub(super) fn panda_move_memo_by_id(&mut self, id: String, notebook_id: String) {
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.move_memo(&id, &notebook_id)));
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(()) => {
                        if let Some(active) = app.panda.active.as_mut().filter(|active| active.id == id) {
                            active.notebook_id = notebook_id;
                        }
                        app.panda.status = "Note moved".into();
                        app.panda_refresh();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_upload_attachment(&mut self, path: String) {
        let Some(active) = self.panda.active.clone() else {
            self.panda.status = "Open a note before adding an attachment".into();
            return;
        };
        let path = path.trim().to_string();
        if path.is_empty() {
            return;
        }
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| {
                    let base_url = api.base_url.clone();
                    runtime().block_on(api.upload_resource(&active.id, &path)).map(|resource| (base_url, resource))
                });
            bridge::update_from_worker(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok((base_url, resource)) => {
                        if app.panda.active.as_ref().is_some_and(|memo| memo.id == active.id) {
                            let filename = resource.filename.unwrap_or_else(|| "attachment".into());
                            let origin = ["/panda/api/v1", "/panda/v1", "/api/v1"]
                                .iter()
                                .find_map(|suffix| base_url.strip_suffix(suffix))
                                .unwrap_or(&base_url);
                            let url = format!("{origin}{}", resource.url);
                            let safe_name = filename.replace('[', "\\[").replace(']', "\\]").replace('(', "\\(").replace(')', "\\)");
                            let link = if resource.mime_type.as_deref().is_some_and(|mime| mime.starts_with("image/")) {
                                format!("![{safe_name}]({url})")
                            } else {
                                format!("[{safe_name}]({url})")
                            };
                            if !app.panda.draft_markdown.is_empty() && !app.panda.draft_markdown.ends_with('\n') {
                                app.panda.draft_markdown.push('\n');
                            }
                            if !app.panda.draft_markdown.is_empty() {
                                app.panda.draft_markdown.push('\n');
                            }
                            app.panda.draft_markdown.push_str(&link);
                            app.panda_bind_editor_doc();
                            app.panda_edit();
                            app.panda.status = format!("Uploaded {}", filename);
                        }
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_toggle_pin(&mut self, memo_id: String) {
        let Some(memo) = self.panda.memos.iter().find(|memo| memo.id == memo_id).cloned() else { return };
        let pinned = !memo.is_pinned;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_memo_pinned(&memo, pinned)));
            bridge::update_from_worker(move |app, _| match result {
                Ok(ack) => {
                    if let Some(item) = app.panda.memos.iter_mut().find(|item| item.id == memo_id) {
                        item.is_pinned = pinned;
                        item.etag = ack.etag.clone();
                        item.revision = ack.revision;
                        item.content_hash = ack.content_hash.clone();
                    }
                    if let Some(active) = app.panda.active.as_mut().filter(|active| active.id == memo_id) {
                        active.etag = ack.etag;
                        active.revision = ack.revision;
                        active.content_hash = ack.content_hash;
                    }
                    app.panda.status = if pinned { "Pinned" } else { "Unpinned" }.into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_toggle_archive(&mut self, memo_id: String) {
        let Some(memo) = self.panda.memos.iter().find(|memo| memo.id == memo_id).cloned() else { return };
        let archived = !memo.is_archived;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_memo_archived(&memo, archived)));
            bridge::update_from_worker(move |app, _| match result {
                Ok(ack) => {
                    if let Some(item) = app.panda.memos.iter_mut().find(|item| item.id == memo_id) {
                        item.is_archived = archived;
                        item.etag = ack.etag.clone();
                        item.revision = ack.revision;
                        item.content_hash = ack.content_hash.clone();
                    }
                    if let Some(active) = app.panda.active.as_mut().filter(|active| active.id == memo_id) {
                        active.etag = ack.etag;
                        active.revision = ack.revision;
                        active.content_hash = ack.content_hash;
                    }
                    app.panda.status = if archived { "Archived" } else { "Removed from archive" }.into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_show_todos(&mut self, show: bool) {
        if self.panda.showing_todos == show {
            return;
        }
        if !show {
            self.panda_close_todo_editor();
        }
        self.panda.showing_todos = show;
        self.panda.active = None;
        if show {
            let pick = self
                .panda
                .selected_todo
                .clone()
                .filter(|id| self.panda.todos.iter().any(|todo| &todo.id == id))
                .or_else(|| self.panda.todos.first().map(|todo| todo.id.clone()));
            if let Some(id) = pick {
                self.panda_select_todo(id);
            }
        }
    }

    /// Open the task workspace on one task, whatever filter is active. A search hit can name a task
    /// that the current filter hides, so the visible list is rebuilt from the cached workspace first.
    pub fn panda_open_todo(&mut self, id: String) {
        if !self.panda.todos.iter().any(|todo| todo.id == id)
            && let Some(snapshot) = self.panda.snapshot.as_ref()
        {
            let mut all: Vec<_> = snapshot.todos_for_search().iter().filter(|todo| !todo.is_deleted).cloned().collect();
            sort_todos_for_display(&mut all, "all");
            self.panda.todos = all;
            self.panda.todo_filter = "all".into();
        }
        self.panda.showing_todos = true;
        self.panda.active = None;
        self.panda_select_todo(id);
    }

    pub(crate) fn panda_compose_todo(&mut self) {
        if !self.panda.connected {
            self.panda.status = "Connect to Panda Server first".into();
            return;
        }
        self.panda_show_todos(true);
        if !matches!(self.panda.todo_filter.as_str(), "all" | "active") {
            show_all_open_tasks(&mut self.panda);
        }
        self.panda.todo_composer_seq = self.panda.todo_composer_seq.wrapping_add(1);
    }

    pub(super) fn panda_queue_ui(&mut self, command: &str) {
        self.panda.ui_command = command.to_owned();
        self.panda.ui_command_seq = self.panda.ui_command_seq.wrapping_add(1);
    }

    pub fn panda_find_linked_notes(server: &str, query: &str) -> Option<Vec<MemoRecord>> {
        let api = client().lock().ok()?.clone().filter(|api| api.base_url == server)?;
        let query = query.trim();
        runtime().block_on(async {
            let rows =
                tokio::time::timeout(std::time::Duration::from_secs(8), api.list_memos(None, (!query.is_empty()).then_some(query), false))
                    .await
                    .ok()?
                    .ok()?;
            Some(rows.into_iter().filter(|note| !note.is_deleted).collect())
        })
    }

    pub fn panda_filter_todos(&mut self, filter: String) {
        let previous = self.panda.selected_todo.clone();
        self.panda_clear_todo_selection();
        self.panda.todo_filter = filter.clone();
        self.panda.todo_generation += 1;
        let generation = self.panda.todo_generation;
        let instance = self.panda.server_url.clone();
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.list_todos(&filter)));
            bridge::update_from_worker(move |app, _| {
                if app.panda.todo_generation != generation || app.panda.server_url != instance {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(todos) => {
                        app.panda.todos = todos;
                        let pick = previous
                            .filter(|id| app.panda.todos.iter().any(|todo| &todo.id == id))
                            .or_else(|| app.panda.todos.first().map(|todo| todo.id.clone()));
                        if let Some(id) = pick {
                            app.panda_select_todo(id);
                        }
                        app.panda.status = format!("Tasks: {filter}");
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_restore_todo(&mut self, todo_id: String) {
        if self.panda.trash_busy {
            return;
        }
        let Some(todo) = self.panda.todos.iter().find(|todo| todo.id == todo_id).cloned() else { return };
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.restore_todo(&todo)));
            bridge::update_from_worker(move |app, _| match result {
                Ok(updated) => {
                    if app.panda.selected_todo.as_deref() == Some(todo_id.as_str()) {
                        app.panda_clear_todo_selection();
                    }
                    app.panda.todos.retain(|item| item.id != todo_id);
                    if app.panda.todo_filter != "trash" {
                        app.panda.todos.insert(0, updated);
                        sort_todos_for_display(&mut app.panda.todos, &app.panda.todo_filter);
                    }
                    app.panda.status = "Task restored".into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_trash_todo(&mut self, todo_id: String) {
        let Some(todo) = self.panda.todos.iter().find(|todo| todo.id == todo_id).cloned() else { return };
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_todo(&todo)));
            bridge::update_from_worker(move |app, _| match result {
                Ok(()) => {
                    if app.panda.selected_todo.as_deref() == Some(todo_id.as_str()) {
                        app.panda_clear_todo_selection();
                    }
                    app.panda.todo_drafts.remove(&todo_id);
                    app.panda.todos.retain(|item| item.id != todo_id);
                    app.panda.status = "Task moved to trash".into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_add_todo(&mut self, title: String) {
        let title = title.trim().to_string();
        if title.is_empty() {
            return;
        }
        let instance = self.panda.server_url.clone();
        let connection = CONNECT_GENERATION.load(Ordering::Relaxed);
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .filter(|api| api.base_url == instance)
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.create_todo(&title)));
            bridge::update_from_worker(move |app, _| {
                if app.panda.server_url != instance || CONNECT_GENERATION.load(Ordering::Relaxed) != connection {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(todo) => {
                        if !matches!(app.panda.todo_filter.as_str(), "all" | "active") {
                            // The task exists on the server now. A filter that hides it would make
                            // "add" look broken, so show every open task instead of dropping it.
                            show_all_open_tasks(&mut app.panda);
                        }
                        let id = todo.id.clone();
                        app.panda.todos.insert(0, todo);
                        sort_todos_for_display(&mut app.panda.todos, &app.panda.todo_filter);
                        app.panda_select_todo(id);
                        app.panda.status = "Task added".into();
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_toggle_todo(&mut self, todo_id: String) {
        let Some(todo) = self.panda.todos.iter().find(|todo| todo.id == todo_id).cloned() else { return };
        let completed = todo.status != "completed";
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_todo_completed(&todo, completed)));
            bridge::update_from_worker(move |app, _| match result {
                Ok(updated) => {
                    let filtered_out = (matches!(app.panda.todo_filter.as_str(), "inbox" | "today" | "upcoming")
                        && updated.status == "completed")
                        || (app.panda.todo_filter == "completed" && updated.status != "completed")
                        || updated.is_deleted;
                    if filtered_out {
                        if app.panda.selected_todo.as_deref() == Some(todo_id.as_str()) {
                            app.panda_clear_todo_selection();
                        }
                        app.panda.todos.retain(|item| item.id != todo_id);
                    } else if let Some(item) = app.panda.todos.iter_mut().find(|item| item.id == todo_id) {
                        *item = updated;
                        sort_todos_for_display(&mut app.panda.todos, &app.panda.todo_filter);
                    }
                    app.panda.status = "Task updated".into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_open_memo(&mut self, memo_id: String) {
        self.panda_open_cached_memo(memo_id, false);
    }

    pub fn panda_create_memo(&mut self) {
        self.panda_create_memo_in(None);
    }

    pub(super) fn panda_create_memo_in(&mut self, target_notebook: Option<String>) {
        self.panda.trash = false;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.selected_tag = None;
        let notebook_id =
            target_notebook.or_else(|| self.panda.selected_notebook.clone()).or_else(|| self.panda.notebooks.first().map(|n| n.id.clone()));
        let Some(notebook_id) = notebook_id else {
            self.panda.status = "Create a notebook on Panda Server first".into();
            return;
        };
        self.panda.loading = true;
        thread::spawn(move || {
            let result =
                client().lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| runtime().block_on(async { api.create_memo(&notebook_id, "Untitled", "").await.map_err(|e| e.message) }),
                );
            match result {
                Ok(memo) => bridge::update_from_worker(move |app, _| {
                    app.panda.loading = false;
                    app.panda.status = "Connected".into();
                    app.panda.saved_text.clear();
                    app.panda.draft_markdown.clear();
                    app.panda.saved_title = "Untitled".into();
                    app.panda.draft_title = "Untitled".into();
                    let row = MemoRecord {
                        id: memo.id.clone(),
                        title: Some("Untitled".into()),
                        excerpt: String::new(),
                        updated_at: String::new(),
                        notebook_id: memo.notebook_id.clone(),
                        tags: memo.tags.clone(),
                        revision: memo.revision,
                        content_hash: memo.content_hash.clone(),
                        etag: memo.etag.clone(),
                        is_pinned: false,
                        is_archived: false,
                        is_deleted: false,
                    };
                    if app.panda.selected_notebook.as_ref().is_none_or(|selected| *selected == row.notebook_id) {
                        app.panda.memos.insert(0, row);
                    }
                    // The new note is what the user asked for, so leave the task workspace and
                    // open it in the editor instead of leaving the screen on the previous one.
                    app.panda_show_todos(false);
                    app.panda.search.clear();
                    app.panda.active = Some(memo);
                    app.panda_bind_editor_doc();
                }),
                Err(error) => bridge::update_from_worker(move |app, _| {
                    app.panda.loading = false;
                    app.panda.status = error;
                }),
            }
        });
    }

    pub fn panda_has_unsaved_note(&self) -> bool {
        self.panda.active.is_some()
            && (self.panda.draft_markdown != self.panda.saved_text || self.panda.draft_title != self.panda.saved_title)
    }

    pub fn panda_has_local_draft(&self) -> bool {
        self.panda.local_revision == Some(self.panda.draft_revision)
    }

    pub fn panda_edit(&mut self) {
        let Some(note) = self.panda.active.as_ref() else { return };
        let id = note.id.clone();
        self.panda.draft_revision = self.panda.draft_revision.wrapping_add(1);
        self.panda.save_error = None;
        let revision = self.panda.draft_revision;
        let draft = LocalDraft {
            title: self.panda.draft_title.clone(),
            markdown: self.panda.draft_markdown.clone(),
            base_etag: Some(note.etag.clone()),
        };
        let url = self.panda.server_url.clone();
        self.panda.drafts_pending.insert(id.clone(), (revision, draft.clone()));
        let sender = self.panda.draft_worker.get_or_insert_with(super::panda_drafts::start);
        if sender.send(super::panda_drafts::Job::Write { url, id, revision, draft }).is_err() {
            self.panda.save_error = Some("The local draft writer stopped".into());
        }
    }

    pub(super) fn panda_draft_written(&mut self, id: &str, revision: u64, result: Result<(), String>) {
        if result.is_ok() && self.panda.drafts_pending.get(id).is_some_and(|(pending, _)| *pending == revision) {
            self.panda.drafts_pending.remove(id);
        }
        if self.panda.active.as_ref().is_none_or(|memo| memo.id != id) || self.panda.draft_revision != revision {
            return;
        }
        match result {
            Ok(()) => {
                self.panda.local_revision = Some(revision);
                self.panda_autosave();
            }
            Err(error) => self.panda.save_error = Some(format!("Could not save the local draft: {error}")),
        }
    }

    pub(super) fn panda_flush_before_quit(&mut self) -> bool {
        self.panda_sync_from_editor();
        let revision = self.panda.draft_revision;
        if self.panda.close_ready == Some(revision) {
            return false;
        }
        let Some(sender) = &self.panda.draft_worker else { return false };
        if !self.panda.closing_note {
            self.panda.closing_note = true;
            if sender.send(super::panda_drafts::Job::Flush(revision)).is_err() {
                self.panda.closing_note = false;
                self.panda.save_error = Some("The local draft writer stopped".into());
            }
        }
        true
    }

    pub(super) fn panda_drafts_flushed(&mut self, revision: u64, result: Result<(), String>, tx: &mut super::fx::Tx) {
        self.panda.closing_note = false;
        if let Err(error) = result {
            self.panda.save_error = Some(format!("Could not save the local draft: {error}"));
            return;
        }
        if self.panda.draft_revision != revision {
            self.quit(tx);
            return;
        }
        self.panda.close_ready = Some(revision);
        self.panda_autosave();
        if !self.panda.saving {
            self.quit(tx);
            return;
        }
        // Give the server a brief chance to acknowledge. The draft is already on disk.
        thread::spawn(move || {
            thread::sleep(std::time::Duration::from_secs(2));
            bridge::update_from_worker(move |app, tx| {
                if app.panda.close_ready == Some(revision) {
                    if app.panda.draft_revision != revision {
                        app.panda.close_ready = None;
                    }
                    app.quit(tx);
                }
            });
        });
    }

    pub fn panda_autosave(&mut self) {
        if !self.panda.connected || self.panda.saving || self.panda.conflict || !self.panda_has_unsaved_note() {
            return;
        }
        let Some(active) = self.panda.active.clone() else { return };
        let url = self.panda.server_url.clone();
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        let markdown = self.panda.draft_markdown.clone();
        let title = self.panda.draft_title.clone();
        self.panda.saving = true;
        self.panda.status = "Saving".into();
        thread::spawn(move || {
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .filter(|api| api.base_url == url)
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.save_memo(&active, &title, &markdown)));
            bridge::update_from_worker(move |app, tx| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation
                    || app.panda.active.as_ref().is_none_or(|note| note.id != active.id)
                {
                    return;
                }
                match result {
                    Ok(ack) => app.panda_saved(&active.id, title, markdown, ack),
                    Err(error) => {
                        app.panda.saving = false;
                        app.panda.conflict = error.revision_conflict;
                        app.panda.status = error.message.clone();
                        app.panda.save_error = Some(error.message);
                    }
                }
                if !app.panda.saving && app.panda.close_ready == Some(app.panda.draft_revision) {
                    app.quit(tx);
                }
            });
        });
    }

    fn panda_saved(&mut self, memo_id: &str, title: String, markdown: String, ack: SaveAck) {
        let Some(active) = &mut self.panda.active else { return };
        if active.id != memo_id {
            return;
        }
        let draft = LocalDraft { title: title.clone(), markdown: markdown.clone(), base_etag: Some(active.etag.clone()) };
        active.etag = ack.etag;
        active.revision = ack.revision;
        active.content_hash = ack.content_hash;
        active.title = Some(title.clone());
        active.markdown.clone_from(&markdown);
        if ack.lease_id.is_some() {
            active.lease_id = ack.lease_id;
        }
        self.panda.saved_text = markdown;
        self.panda.saved_title = title;
        if let Some(doc) = self.ed.docs.iter_mut().find(|doc| Some(doc.id) == self.panda.editor_doc_id)
            && doc.buf.text() == self.panda.saved_text
        {
            doc.buf.mark_saved(doc.buf.version(), None);
        }
        if let Some(row) = self.panda.memos.iter_mut().find(|row| row.id == memo_id) {
            cache::update_note_summary(row, active);
        }
        self.panda.snapshot_edit = self.panda.snapshot_edit.wrapping_add(1);
        if let Some(snapshot) = &mut self.panda.snapshot {
            snapshot.acknowledge_note(active);
        }
        let url = self.panda.server_url.clone();
        let note = active.clone();
        let has_pending_changes = self.panda.draft_markdown != self.panda.saved_text || self.panda.draft_title != self.panda.saved_title;
        if self.panda.drafts_pending.get(memo_id).is_some_and(|(_, pending)| *pending == draft) {
            self.panda.drafts_pending.remove(memo_id);
        }
        if let Some(sender) = &self.panda.draft_worker {
            let _ = sender.send(super::panda_drafts::Job::Clear { url: url.clone(), id: memo_id.to_owned(), draft });
        }
        thread::spawn(move || {
            if let Err(error) = cache::save_acknowledged_note(&url, &note) {
                eprintln!("Could not update the offline note: {error}");
            }
        });
        self.panda.saving = false;
        self.panda.save_error = None;
        self.panda.status = "Saved".into();
        if has_pending_changes {
            self.panda_edit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn showing_all_open_tasks_clears_a_filter_that_would_hide_the_new_task() {
        let mut state =
            PandaState { todo_filter: "today".into(), snapshot: Some(cache::Snapshot::default()), ..Default::default() };
        show_all_open_tasks(&mut state);
        assert_eq!(state.todo_filter, "all");
        assert_eq!(state.todo_generation, 1);
        assert!(state.todos.is_empty());
    }

    #[test]
    fn pagination_rejects_a_cursor_that_does_not_advance() {
        // A u64 cursor must move forward, and a string cursor must not repeat.
        assert!(advance_u64_cursor("Sync", 0, 10, 11, true).is_ok());
        assert!(advance_u64_cursor("Sync", 0, 10, 10, true).is_err());
        assert!(advance_u64_cursor("Sync", 0, 10, 9, true).is_err());
        assert!(advance_u64_cursor("Sync", 0, 10, 10, false).is_ok());
        assert!(advance_str_cursor("Memos", 0, Some("a"), "b", true).is_ok());
        assert!(advance_str_cursor("Memos", 0, Some("a"), "a", true).is_err());
        assert!(advance_str_cursor("Memos", 0, None, "a", true).is_ok());
    }

    #[test]
    fn pagination_rejects_too_many_pages() {
        assert!(advance_u64_cursor("Sync", MAX_SYNC_PAGES, 0, 1, true).is_err());
        assert!(advance_str_cursor("Todos", MAX_SYNC_PAGES, Some("a"), "b", true).is_err());
        assert!(advance_str_cursor("Todos", MAX_SYNC_PAGES - 1, Some("a"), "b", true).is_ok());
    }

    #[test]
    fn resource_links_keep_the_configured_api_prefix() {
        let base = "https://panda.example/panda/api/v1";
        for reference in [
            "/api/v1/resources/abc-123/blob",
            "https://panda.example/api/v1/resources/abc-123/blob",
            "https://panda.example/panda/api/v1/resources/abc-123/blob",
        ] {
            assert_eq!(resource_blob_url(base, reference).unwrap().as_str(), "https://panda.example/panda/api/v1/resources/abc-123/blob");
        }
        assert!(resource_blob_url(base, "https://other.example/api/v1/resources/abc-123/blob").is_none());
        assert!(resource_blob_url(base, "/api/v1/resources/a/b/blob").is_none());
    }

    #[test]
    fn every_json_body_carries_the_protocol_version() {
        let added = with_protocol_version(serde_json::json!({ "ids": ["a"], "include_content": false }));
        assert_eq!(added["protocol_version"], serde_json::json!(PROTOCOL_VERSION));
        assert_eq!(added["ids"], serde_json::json!(["a"]));
        let explicit = with_protocol_version(serde_json::json!({ "protocol_version": 9, "ids": [] }));
        assert_eq!(explicit["protocol_version"], serde_json::json!(9));
        let list = serde_json::json!([1, 2]);
        assert_eq!(with_protocol_version(list.clone()), list);
    }

    #[test]
    fn parses_panda_sync_api_fixtures() {
        let page: SyncPullPage = serde_json::from_value(serde_json::json!({
            "protocol_version": 1,
            "sync_epoch": 7,
            "cursor": 42,
            "has_more": false,
            "changes": [{
                "id": 42,
                "entity_type": "todo",
                "entity_id": "todo-1",
                "operation": "upsert",
                "payload_kind": "full",
                "payload_json": "{\"id\":\"todo-1\",\"title\":\"Call\",\"note\":\"\",\"status\":\"open\",\"priority\":1,\"revision\":3,\"etag\":\"todo-v3\",\"is_deleted\":false}",
                "created_at": "2026-12-02T00:00:00Z"
            }]
        }))
        .expect("sync pull fixture");

        assert_eq!(page.cursor, 42);
        assert_eq!(page.sync_epoch, 7);
        let todo: TodoRecord = serde_json::from_str(page.changes[0].payload_json.as_deref().unwrap()).expect("todo payload fixture");
        assert_eq!(todo.title, "Call");
        assert_eq!(todo.revision, 3);
    }

    #[test]
    fn remote_active_note_refreshes_when_local_editor_is_clean() {
        let mut state = PandaState::default();
        state.active =
            Some(ActiveMemo { id: "memo-1".into(), title: Some("Old title".into()), markdown: "old body".into(), ..ActiveMemo::default() });
        state.saved_title = "Old title".into();
        state.saved_text = "old body".into();
        state.draft_title = state.saved_title.clone();
        state.draft_markdown = state.saved_text.clone();

        apply_workspace_sync(
            &mut state,
            WorkspaceSync {
                active_remote_changed: true,
                active_reload: Some(ActiveMemo {
                    id: "memo-1".into(),
                    title: Some("New title".into()),
                    markdown: "new body".into(),
                    ..ActiveMemo::default()
                }),
                ..WorkspaceSync::default()
            },
        );

        assert_eq!(state.draft_title, "New title");
        assert_eq!(state.draft_markdown, "new body");
        assert!(!state.conflict);
    }

    #[test]
    fn remote_note_change_keeps_a_dirty_local_draft() {
        let mut state = PandaState {
            active: Some(ActiveMemo { id: "memo-1".into(), ..ActiveMemo::default() }),
            saved_title: "Saved".into(),
            draft_title: "Local edit".into(),
            saved_text: "body".into(),
            draft_markdown: "body".into(),
            ..Default::default()
        };

        apply_workspace_sync(
            &mut state,
            WorkspaceSync {
                active_remote_changed: true,
                active_reload: Some(ActiveMemo {
                    id: "memo-1".into(),
                    title: Some("Remote".into()),
                    markdown: "remote".into(),
                    ..ActiveMemo::default()
                }),
                ..WorkspaceSync::default()
            },
        );

        assert_eq!(state.draft_title, "Local edit");
        assert!(state.conflict);
    }
}
