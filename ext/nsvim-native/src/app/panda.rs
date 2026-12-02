//! Panda Server connection and note editing state.

use std::sync::{Mutex, OnceLock};
use std::thread;

use reqwest::{Client, Method};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::bridge;

const PROTOCOL_VERSION: u32 = 1;
const CREDENTIAL_SERVICE: &str = "org.panda-note.desktop-next";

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
        let http = Client::builder().timeout(std::time::Duration::from_secs(30)).build().unwrap_or_else(|_| Client::new());
        Self { http, base_url: normalized, token }
    }

    async fn request<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<serde_json::Value>) -> Result<T, PandaApiError> {
        let mut request =
            self.http.request(method, format!("{}{path}", self.base_url)).bearer_auth(&self.token).header("Accept", "application/json");
        if let Some(body) = body {
            request = request.json(&body);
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

    async fn create_notebook(&self, name: &str, parent_id: Option<&str>) -> Result<NotebookRecord, PandaApiError> {
        self.request(Method::POST, "/notebooks", Some(serde_json::json!({ "name": name, "parent_id": parent_id }))).await
    }

    async fn rename_notebook(&self, id: &str, name: &str) -> Result<NotebookRecord, PandaApiError> {
        self.request(Method::PATCH, &format!("/notebooks/{id}"), Some(serde_json::json!({ "name": name }))).await
    }

    async fn delete_notebook(&self, id: &str) -> Result<(), PandaApiError> {
        self.request::<serde_json::Value>(Method::DELETE, &format!("/notebooks/{id}"), None).await?;
        Ok(())
    }

    async fn list_memos(&self, notebook_id: Option<&str>, query: Option<&str>, trash: bool) -> Result<Vec<MemoRecord>, PandaApiError> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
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
        loop {
            let mut url = format!("/todos?filter={}&limit=200", encode_query(filter));
            if let Some(next) = &cursor {
                url.push_str(&format!("&cursor={}", encode_query(next)));
            }
            let response: TodoPage = self.request(Method::GET, &url, None).await?;
            all.extend(response.items);
            let Some(next) = response.next_cursor else { return Ok(all) };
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
        self.request::<serde_json::Value>(
            Method::DELETE,
            &format!(
                "/todos/{}?base_revision={}&if_match_etag={}&permanent=false",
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
    format!("panda-desktop-next-{}-{now}", std::process::id())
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

fn draft_path(memo_id: &str) -> Option<std::path::PathBuf> {
    let id: String = memo_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if id.is_empty() {
        return None;
    }
    dirs::data_local_dir().map(|root| root.join("Panda Desktop Next").join("drafts").join(format!("{id}.json")))
}

fn server_profile_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|root| root.join("Panda Desktop Next").join("server.json"))
}

fn saved_server_urls() -> Vec<String> {
    server_profile_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .map(|value| {
            value
                .get("server_urls")
                .and_then(serde_json::Value::as_array)
                .map(|items| items.iter().filter_map(serde_json::Value::as_str).map(str::to_string).collect())
                .unwrap_or_else(|| {
                    value.get("server_url").and_then(serde_json::Value::as_str).map(|url| vec![url.to_string()]).unwrap_or_default()
                })
        })
        .unwrap_or_default()
}

fn persist_server_url(server_url: &str) -> std::io::Result<()> {
    let Some(path) = server_profile_path() else { return Ok(()) };
    let parent = path.parent().ok_or_else(|| std::io::Error::other("server profile has no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let mut urls = saved_server_urls();
    urls.retain(|url| url != server_url);
    urls.insert(0, server_url.to_string());
    urls.truncate(8);
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::json!({ "server_urls": urls }).to_string())?;
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    std::fs::rename(temp, path)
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
struct ResourceRecord {
    filename: Option<String>,
    url: String,
    mime_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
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

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NotebookRecord {
    pub id: String,
    pub name: String,
    pub depth: i32,
    pub memo_count: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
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

#[derive(Debug, Clone, Default, Deserialize)]
struct EditLease {
    id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct LocalDraft {
    title: String,
    markdown: String,
}

#[derive(Debug, Clone)]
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

pub struct PandaState {
    pub server_url: String,
    pub server_profiles: Vec<String>,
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
    pub search: String,
    pub todos: Vec<TodoRecord>,
    pub todo_filter: String,
    pub todo_generation: u64,
    pub selected_todo: Option<String>,
    pub todo_title_draft: String,
    pub todo_note_draft: String,
    pub todo_due_date_draft: String,
    pub todo_priority_draft: String,
    pub todo_linked_memo_draft: Option<String>,
    pub showing_todos: bool,
    pub active: Option<ActiveMemo>,
    pub saved_text: String,
    pub saved_title: String,
    pub draft_title: String,
    pub saving: bool,
    pub conflict: bool,
    pub draft_markdown: String,
}

impl Default for PandaState {
    fn default() -> Self {
        Self {
            server_url: saved_server_urls().first().cloned().unwrap_or_default(),
            server_profiles: saved_server_urls(),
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
            search: String::new(),
            todos: Vec::new(),
            todo_filter: "all".into(),
            todo_generation: 0,
            selected_todo: None,
            todo_title_draft: String::new(),
            todo_note_draft: String::new(),
            todo_due_date_draft: String::new(),
            todo_priority_draft: "0".into(),
            todo_linked_memo_draft: None,
            showing_todos: false,
            active: None,
            saved_text: String::new(),
            saved_title: String::new(),
            draft_title: String::new(),
            saving: false,
            conflict: false,
            draft_markdown: String::new(),
        }
    }
}

impl super::App {
    pub fn panda_set_markdown(&mut self, markdown: String) {
        self.panda.draft_markdown = markdown;
        self.panda_edit();
    }

    pub fn panda_set_title(&mut self, title: String) {
        self.panda.draft_title = title;
        self.panda_edit();
    }

    pub fn panda_connect(&mut self, server_url: String, token: String) {
        self.panda.loading = true;
        self.panda.status = "Connecting to Panda Server".into();
        thread::spawn(move || {
            let normalized = PandaApi::new(server_url.clone(), String::new());
            let token = if token.trim().is_empty() {
                load_api_token(&normalized.base_url).ok().flatten().unwrap_or_default()
            } else {
                token.trim().to_string()
            };
            let api = PandaApi::new(server_url.clone(), token);
            let result = if api.token.is_empty() {
                Err("Enter an API token or save one in the system credential store".to_string())
            } else {
                runtime().block_on(async {
                    let notebooks = api.list_notebooks().await.map_err(|e| e.message)?;
                    let memos = api.list_memos(None, None, false).await.map_err(|e| e.message)?;
                    let todos = api.list_todos("all").await.map_err(|e| e.message)?;
                    Ok::<_, String>((notebooks, memos, todos))
                })
            };
            let vault_warning = if result.is_ok() { store_api_token(&api.base_url, &api.token).err() } else { None };
            if result.is_ok() {
                *client().lock().expect("Panda API lock") = Some(api);
                let _ = persist_server_url(&server_url);
            }
            let server_profiles = saved_server_urls();
            bridge::update(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok((notebooks, memos, todos)) => {
                        app.panda.connected = true;
                        app.panda.server_url = server_url;
                        app.panda.server_profiles = server_profiles;
                        app.panda.notebooks = notebooks;
                        app.panda.memos = memos;
                        app.panda.todos = todos;
                        app.panda.status = vault_warning.map_or_else(
                            || "Connected".into(),
                            |error| format!("Connected · token not saved to credential store: {error}"),
                        );
                        app.panda.selected_notebook = None;
                        app.panda.trash = false;
                    }
                    Err(error) => app.panda.status = error,
                }
            });
        });
    }

    pub fn panda_filter_notebook(&mut self, notebook_id: Option<String>) {
        self.panda.selected_notebook = notebook_id.clone();
        self.panda.selected_tag = None;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.trash = false;
        self.panda.loading = true;
        self.panda.list_generation += 1;
        let generation = self.panda.list_generation;
        let query = self.panda.search.clone();
        thread::spawn(move || {
            let result =
                client().lock().expect("Panda API lock").clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| {
                        runtime()
                            .block_on(async { api.list_memos(notebook_id.as_deref(), Some(&query), false).await.map_err(|e| e.message) })
                    },
                );
            bridge::update(move |app, _| {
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

    pub fn panda_refresh(&mut self) {
        self.panda.loading = true;
        self.panda.list_generation += 1;
        let generation = self.panda.list_generation;
        let notebook = self.panda.selected_notebook.clone();
        let query = self.panda.search.clone();
        let trash = self.panda.trash;
        thread::spawn(move || {
            let result =
                client().lock().expect("Panda API lock").clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| {
                        runtime().block_on(async { api.list_memos(notebook.as_deref(), Some(&query), trash).await.map_err(|e| e.message) })
                    },
                );
            bridge::update(move |app, _| {
                if app.panda.list_generation != generation {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(memos) => {
                        app.panda.memos = memos;
                        app.panda.status = "Synced".into();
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.create_notebook(&name, (!parent_id.is_empty()).then_some(parent_id.as_str()))));
            bridge::update(move |app, _| {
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
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.rename_notebook(&notebook_id, &name)));
            bridge::update(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(notebook) => {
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

    pub fn panda_delete_notebook(&mut self, notebook_id: String) {
        let id = notebook_id;
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_notebook(&id)));
            bridge::update(move |app, _| {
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| "Connect to Panda Server first".to_string())
                .and_then(|api| runtime().block_on(async { api.list_memos(None, Some(&query), show).await.map_err(|e| e.message) }));
            bridge::update(move |app, _| {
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_memo_tags(&active, tags.clone())));
            bridge::update(move |app, _| match result {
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

    pub fn panda_trash_memo(&mut self, memo_id: String) {
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_memo(&memo_id, false)));
            bridge::update(move |app, _| {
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
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_memo(&memo_id, true)));
            bridge::update(move |app, _| {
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
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.restore_memo(&memo_id)));
            bridge::update(move |app, _| {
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
        let id = memo.id.clone();
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.move_memo(&id, &notebook_id)));
            bridge::update(move |app, _| {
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| {
                    let base_url = api.base_url.clone();
                    runtime().block_on(api.upload_resource(&active.id, &path)).map(|resource| (base_url, resource))
                });
            bridge::update(move |app, _| {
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
                            app.panda_edit();
                            app.panda.status = format!("Uploaded {}", filename);
                        }
                    }
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    pub fn panda_search(&mut self, query: String) {
        self.panda.search = query.clone();
        self.panda.loading = true;
        self.panda.list_generation += 1;
        let generation = self.panda.list_generation;
        let notebook = self.panda.selected_notebook.clone();
        let trash = self.panda.trash;
        thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(250));
            let result =
                client().lock().expect("Panda API lock").clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| {
                        runtime().block_on(async { api.list_memos(notebook.as_deref(), Some(&query), trash).await.map_err(|e| e.message) })
                    },
                );
            bridge::update(move |app, _| {
                if app.panda.list_generation != generation || app.panda.search != query {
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

    pub fn panda_toggle_pin(&mut self, memo_id: String) {
        let Some(memo) = self.panda.memos.iter().find(|memo| memo.id == memo_id).cloned() else { return };
        let pinned = !memo.is_pinned;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_memo_pinned(&memo, pinned)));
            bridge::update(move |app, _| match result {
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_memo_archived(&memo, archived)));
            bridge::update(move |app, _| match result {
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
        self.panda.showing_todos = show;
        self.panda.active = None;
    }

    pub fn panda_filter_todos(&mut self, filter: String) {
        self.panda.todo_filter = filter.clone();
        self.panda.selected_todo = None;
        self.panda.todo_title_draft.clear();
        self.panda.todo_note_draft.clear();
        self.panda.todo_due_date_draft.clear();
        self.panda.todo_priority_draft = "0".into();
        self.panda.todo_linked_memo_draft = None;
        self.panda.todo_generation += 1;
        let generation = self.panda.todo_generation;
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.list_todos(&filter)));
            bridge::update(move |app, _| {
                if app.panda.todo_generation != generation {
                    return;
                }
                app.panda.loading = false;
                match result {
                    Ok(todos) => {
                        app.panda.todos = todos;
                        if let Some(first) = app.panda.todos.first() {
                            let id = first.id.clone();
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
        let Some(todo) = self.panda.todos.iter().find(|todo| todo.id == todo_id).cloned() else { return };
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.restore_todo(&todo)));
            bridge::update(move |app, _| match result {
                Ok(updated) => {
                    app.panda.todos.retain(|item| item.id != todo_id);
                    if app.panda.todo_filter != "trash" {
                        app.panda.todos.insert(0, updated);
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.delete_todo(&todo)));
            bridge::update(move |app, _| match result {
                Ok(()) => {
                    app.panda.todos.retain(|item| item.id != todo_id);
                    app.panda.selected_todo = None;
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
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.create_todo(&title)));
            bridge::update(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(todo) => {
                        let id = todo.id.clone();
                        app.panda.todos.insert(0, todo);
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
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.set_todo_completed(&todo, completed)));
            bridge::update(move |app, _| match result {
                Ok(updated) => {
                    let filtered_out = (app.panda.todo_filter == "inbox" && updated.status == "completed")
                        || (app.panda.todo_filter == "completed" && updated.status != "completed")
                        || updated.is_deleted;
                    if filtered_out {
                        app.panda.todos.retain(|item| item.id != todo_id);
                        if app.panda.selected_todo.as_deref() == Some(todo_id.as_str()) {
                            app.panda.selected_todo = None;
                            app.panda.todo_title_draft.clear();
                            app.panda.todo_note_draft.clear();
                            app.panda.todo_due_date_draft.clear();
                            app.panda.todo_priority_draft = "0".into();
                        }
                    } else if let Some(item) = app.panda.todos.iter_mut().find(|item| item.id == todo_id) {
                        *item = updated;
                    }
                    app.panda.status = "Task updated".into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_select_todo(&mut self, todo_id: String) {
        let Some(todo) = self.panda.todos.iter().find(|todo| todo.id == todo_id) else { return };
        self.panda.selected_todo = Some(todo.id.clone());
        self.panda.todo_title_draft = todo.title.clone();
        self.panda.todo_note_draft = todo.note.clone();
        self.panda.todo_due_date_draft = todo.due_date.clone().unwrap_or_default();
        self.panda.todo_priority_draft = todo.priority.to_string();
        self.panda.todo_linked_memo_draft = todo.linked_memo_id.clone();
    }

    pub fn panda_edit_todo_title(&mut self, value: String) {
        self.panda.todo_title_draft = value;
    }
    pub fn panda_edit_todo_note(&mut self, value: String) {
        self.panda.todo_note_draft = value;
    }
    pub fn panda_edit_todo_due_date(&mut self, value: String) {
        self.panda.todo_due_date_draft = value;
    }
    pub fn panda_edit_todo_priority(&mut self, value: String) {
        self.panda.todo_priority_draft = value;
    }
    pub fn panda_edit_todo_linked_memo(&mut self, value: String) {
        self.panda.todo_linked_memo_draft = (!value.is_empty()).then_some(value);
    }

    pub fn panda_save_selected_todo(&mut self) {
        self.panda_save_todo(
            self.panda.todo_title_draft.clone(),
            self.panda.todo_note_draft.clone(),
            self.panda.todo_due_date_draft.clone(),
            self.panda.todo_priority_draft.clone(),
        );
    }

    pub fn panda_save_todo(&mut self, title: String, note: String, due_date: String, priority: String) {
        let Some(todo) = self.panda.selected_todo.as_ref().and_then(|id| self.panda.todos.iter().find(|todo| &todo.id == id)).cloned()
        else {
            return;
        };
        let title = title.trim().to_string();
        if title.is_empty() {
            self.panda.status = "Task title cannot be empty".into();
            return;
        }
        let due_date = (!due_date.trim().is_empty()).then(|| due_date.trim().to_string());
        let priority = priority.trim().parse::<i64>().unwrap_or(todo.priority).clamp(0, 3);
        let linked_memo_id = self.panda.todo_linked_memo_draft.clone();
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| {
                    runtime().block_on(api.update_todo(&todo, &title, &note, due_date.as_deref(), priority, linked_memo_id.as_deref()))
                });
            bridge::update(move |app, _| match result {
                Ok(updated) => {
                    if let Some(item) = app.panda.todos.iter_mut().find(|item| item.id == updated.id) {
                        *item = updated.clone();
                    }
                    if app.panda.selected_todo.as_deref() == Some(updated.id.as_str()) {
                        app.panda.todo_title_draft = updated.title;
                        app.panda.todo_note_draft = updated.note;
                        app.panda.todo_due_date_draft = updated.due_date.unwrap_or_default();
                        app.panda.todo_priority_draft = updated.priority.to_string();
                        app.panda.todo_linked_memo_draft = updated.linked_memo_id;
                    }
                    app.panda.status = "Task saved".into();
                }
                Err(error) => app.panda.status = error.message,
            });
        });
    }

    pub fn panda_open_memo(&mut self, memo_id: String) {
        self.panda.loading = true;
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| "Connect to Panda Server first".to_string())
                .and_then(|api| runtime().block_on(async { api.open_memo(&memo_id).await.map_err(|e| e.message) }));
            let recovered = result.as_ref().ok().and_then(|memo| {
                draft_path(&memo.id)
                    .and_then(|path| std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<LocalDraft>(&bytes).ok()))
            });
            bridge::update(move |app, _| {
                app.panda.loading = false;
                match result {
                    Ok(memo) => {
                        app.panda.saved_text = memo.markdown.clone();
                        app.panda.saved_title = memo.title.clone().unwrap_or_default();
                        app.panda.draft_title = app.panda.saved_title.clone();
                        let draft = recovered
                            .filter(|draft| draft.markdown != memo.markdown || draft.title != memo.title.clone().unwrap_or_default());
                        app.panda.draft_markdown = draft.as_ref().map_or_else(|| memo.markdown.clone(), |draft| draft.markdown.clone());
                        if let Some(draft) = &draft {
                            app.panda.draft_title = draft.title.clone();
                        }
                        app.panda.active = Some(memo);
                        app.panda.saving = false;
                        app.panda.conflict = false;
                        if app.panda.draft_markdown != app.panda.saved_text || app.panda.draft_title != app.panda.saved_title {
                            app.panda.status = "Recovered a local draft".into();
                            app.panda_edit();
                        } else {
                            app.panda.status = "Connected".into();
                        }
                    }
                    Err(error) => app.panda.status = error,
                }
            });
        });
    }

    pub fn panda_create_memo(&mut self) {
        self.panda.trash = false;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.selected_tag = None;
        let notebook_id = self.panda.selected_notebook.clone().or_else(|| self.panda.notebooks.first().map(|n| n.id.clone()));
        let Some(notebook_id) = notebook_id else {
            self.panda.status = "Create a notebook on Panda Server first".into();
            return;
        };
        self.panda.loading = true;
        thread::spawn(move || {
            let result =
                client().lock().expect("Panda API lock").clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| runtime().block_on(async { api.create_memo(&notebook_id, "Untitled", "").await.map_err(|e| e.message) }),
                );
            match result {
                Ok(memo) => bridge::update(move |app, _| {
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
                    app.panda.memos.insert(0, row);
                    app.panda.active = Some(memo);
                }),
                Err(error) => bridge::update(move |app, _| {
                    app.panda.loading = false;
                    app.panda.status = error;
                }),
            }
        });
    }

    pub fn panda_edit(&mut self) {
        let markdown = self.panda.draft_markdown.clone();
        let title = self.panda.draft_title.clone();
        if markdown == self.panda.saved_text && title == self.panda.saved_title {
            return;
        }
        let memo_id = self.panda.active.as_ref().map(|memo| memo.id.clone());
        let active_id = memo_id.clone();
        self.panda.status = "Unsaved changes".into();
        thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(650));
            if let Some(path) = memo_id.as_deref().and_then(draft_path) {
                let write = (|| {
                    let parent = path.parent().ok_or_else(|| std::io::Error::other("draft has no parent folder"))?;
                    std::fs::create_dir_all(parent)?;
                    let temp = path.with_extension("json.tmp");
                    let draft = LocalDraft { title: title.clone(), markdown: markdown.clone() };
                    std::fs::write(&temp, serde_json::to_vec(&draft).map_err(std::io::Error::other)?)?;
                    if path.exists() {
                        std::fs::remove_file(&path)?;
                    }
                    std::fs::rename(temp, path)
                })();
                if let Err(error) = write {
                    bridge::update(move |app, _| app.panda.status = format!("Local draft write failed: {error}"));
                    return;
                }
            }
            bridge::update(move |app, _| {
                if app.panda.draft_markdown == markdown
                    && app.panda.draft_title == title
                    && app.panda.active.as_ref().map(|memo| memo.id.as_str()) == active_id.as_deref()
                {
                    app.panda_autosave();
                }
            });
        });
    }

    pub fn panda_autosave(&mut self) {
        let Some(active) = self.panda.active.clone() else { return };
        let markdown = self.panda.draft_markdown.clone();
        let title = self.panda.draft_title.clone();
        if (markdown == self.panda.saved_text && title == self.panda.saved_title) || self.panda.saving {
            return;
        }
        self.panda.saving = true;
        self.panda.status = "Saving".into();
        thread::spawn(move || {
            let result = client()
                .lock()
                .expect("Panda API lock")
                .clone()
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.save_memo(&active, &title, &markdown)));
            match result {
                Ok(ack) => bridge::update(move |app, _| app.panda_saved(&active.id, title, markdown, ack)),
                Err(error) if error.revision_conflict => {
                    bridge::update(move |app, _| app.panda_conflict(&active.id, markdown, error.message))
                }
                Err(error) => bridge::update(move |app, _| {
                    app.panda.saving = false;
                    app.panda.status = error.message;
                }),
            }
        });
    }

    fn panda_saved(&mut self, memo_id: &str, title: String, markdown: String, ack: SaveAck) {
        let Some(active) = &mut self.panda.active else { return };
        if active.id != memo_id {
            return;
        }
        active.etag = ack.etag;
        active.revision = ack.revision;
        active.content_hash = ack.content_hash;
        active.title = Some(title.clone());
        if ack.lease_id.is_some() {
            active.lease_id = ack.lease_id;
        }
        self.panda.saved_text = markdown;
        self.panda.saved_title = title;
        if let Some(row) = self.panda.memos.iter_mut().find(|row| row.id == memo_id) {
            row.title = Some(self.panda.saved_title.clone());
            row.excerpt = memo_excerpt(&self.panda.saved_text);
            row.etag = active.etag.clone();
            row.revision = active.revision;
            row.content_hash = active.content_hash.clone();
        }
        self.panda.saving = false;
        self.panda.status = "Saved".into();
        if let Some(path) = draft_path(memo_id) {
            thread::spawn(move || {
                let _ = std::fs::remove_file(path);
            });
        }
        if self.panda.draft_markdown != self.panda.saved_text || self.panda.draft_title != self.panda.saved_title {
            self.panda_autosave();
        }
    }

    fn panda_conflict(&mut self, memo_id: &str, markdown: String, error: String) {
        self.panda.saving = false;
        self.panda.conflict = true;
        self.panda.status = format!("Server revision changed. Local draft kept. {error}");
        let Some(active) = self.panda.active.clone() else { return };
        if active.id != memo_id {
            return;
        }
        let title = format!("{} (Conflict)", self.panda.draft_title);
        thread::spawn(move || {
            let result =
                client().lock().expect("Panda API lock").clone().ok_or_else(|| "Connect to Panda Server first".to_string()).and_then(
                    |api| {
                        runtime().block_on(async { api.create_memo(&active.notebook_id, &title, &markdown).await.map_err(|e| e.message) })
                    },
                );
            if let Err(error) = result {
                bridge::update(move |app, _| app.panda.status = format!("Local draft kept. Conflict copy failed: {error}"));
            }
        });
    }
}
