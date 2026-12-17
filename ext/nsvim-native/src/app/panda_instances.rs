//! Saved Panda Server instances and connection changes.

use std::sync::atomic::Ordering;
use std::thread;

use nsh_core::prelude::JsObject;
use reqwest::{Method, Url};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{CONNECT_GENERATION, CREDENTIAL_SERVICE, PROFILE_WRITE, PandaApi, WorkspaceSync, apply_workspace_sync, cache, client,
    load_api_token, load_sync_checkpoint, normalize_base_url, persist_sync_checkpoint, runtime, server_profile_path, store_api_token};
use crate::{app::App, bridge};

#[derive(Clone, Debug, Default, PartialEq, Eq, JsObject)]
pub struct Instance {
    pub url: String,
    pub name: String,
}

fn read_profile(path: &std::path::Path) -> Value {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn instances(profile: &Value) -> Vec<Instance> {
    let urls: Vec<&str> = match profile["server_urls"].as_array() {
        Some(rows) => rows.iter().filter_map(Value::as_str).collect(),
        None => profile["server_url"].as_str().into_iter().collect(),
    };
    let mut rows: Vec<Instance> = Vec::new();
    for raw in urls.into_iter().filter(|url| !url.trim().is_empty()) {
        let url = normalize_base_url(raw);
        if rows.iter().any(|row| row.url == url) {
            continue;
        }
        let name = profile["instance_names"][&url].as_str().filter(|name| !name.is_empty()).map(str::to_owned)
            .unwrap_or_else(|| Url::parse(&url).ok().and_then(|parsed| parsed.host_str().map(str::to_owned)).unwrap_or_else(|| url.clone()));
        rows.push(Instance { url, name });
    }
    rows
}

pub(super) fn saved_instances() -> Vec<Instance> {
    server_profile_path().map(|path| instances(&read_profile(&path))).unwrap_or_default()
}

fn update_profiles(edit: impl FnOnce(&mut Vec<Instance>)) -> Result<Vec<Instance>, String> {
    let _guard = PROFILE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let path = server_profile_path().ok_or("Panda Note has no configuration directory")?;
    let parent = path.parent().ok_or("Panda Note has no configuration directory")?;
    let mut profile = read_profile(&path);
    let mut rows = instances(&profile);
    edit(&mut rows);
    profile["server_urls"] = json!(rows.iter().map(|row| &row.url).collect::<Vec<_>>());
    profile["instance_names"] = Value::Object(rows.iter().map(|row| (row.url.clone(), json!(row.name))).collect());
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    crate::services::io::write_atomic(&path, profile.to_string().as_bytes()).map_err(|error| error.to_string())?;
    Ok(rows)
}

#[derive(Default)]
pub struct InstanceRequest {
    pub previous_url: String,
    pub name: String,
    pub url: String,
    pub token: String,
    pub username: String,
    pub password: String,
}

fn validate_url(raw: &str) -> Result<String, &'static str> {
    if raw.trim().is_empty() {
        return Err("Enter an API URL");
    }
    let url = normalize_base_url(raw);
    let parsed = Url::parse(raw.trim()).map_err(|_| "Enter a complete HTTP or HTTPS URL")?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() || !parsed.username().is_empty()
        || parsed.password().is_some() || parsed.query().is_some() || parsed.fragment().is_some()
    {
        return Err("Use an HTTP or HTTPS API URL without credentials, query, or fragment");
    }
    Ok(url)
}

impl InstanceRequest {
    fn fetch(&self, instance: &Instance) -> Result<(PandaApi, cache::Snapshot, WorkspaceSync, bool), String> {
        #[derive(Deserialize)]
        struct Login {
            session_token: String,
        }
        #[derive(Deserialize)]
        struct Token {
            token: Option<String>,
        }
        let checkpoint = load_sync_checkpoint(&instance.url);
        let new_token = !self.token.trim().is_empty() || !self.username.trim().is_empty();
        let token = if new_token { self.token.trim().to_owned() } else {
            load_api_token(&instance.url).map_err(|error| format!("Could not read the saved API token: {error}"))?
                .ok_or("This instance needs an API token or a login.")?
        };
        let mut api = PandaApi::new(instance.url.clone(), token);
        let (snapshot, sync) = runtime().block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(25), async {
                if !self.username.trim().is_empty() {
                    let login: Login = api.request(Method::POST, "/auth/login", Some(json!({
                        "username": self.username.trim(), "password": self.password, "device_id": checkpoint.device_id,
                    }))).await.map_err(|error| error.message)?;
                    api.token = login.session_token;
                    let credential: Token = api.request(Method::POST, "/api-tokens", Some(json!({
                        "name": format!("Panda Desktop Next ({})", instance.name), "scopes": [],
                    }))).await.map_err(|error| error.message)?;
                    api.token = credential.token.ok_or("Panda Server did not return an API token")?;
                }
                cache::sync(&api, false, None, false).await
            }).await.map_err(|_| "Connection timed out. Check the API URL and network.")?
        })?;
        Ok((api, snapshot, sync, new_token))
    }
}

impl App {
    fn instance_can_leave(&mut self) -> bool {
        self.panda_sync_from_editor();
        if self.panda.saving || self.panda_has_unsaved_note() || self.panda_todo_dirty()
            || self.panda.todo_saving.is_some() || !self.panda.todo_drafts.is_empty()
        {
            self.panda.instance_status = "Save your open note or task changes before switching instances.".into();
            return false;
        }
        true
    }

    fn clear_instance_workspace(&mut self) {
        self.panda_clear_todo_selection();
        self.panda.list_generation = self.panda.list_generation.wrapping_add(1);
        self.panda.todo_generation = self.panda.todo_generation.wrapping_add(1);
        self.panda.active = None;
        self.panda.editor_memo_id = None;
        if let Some(id) = self.panda.editor_doc_id.take()
            && let Some(index) = self.ed.docs.iter().position(|doc| doc.id == id)
        {
            self.ed.close(index);
            self.ed.mode = self.ed.rest_mode();
            self.apply_doc_opts();
        }
        self.panda.selected_notebook = None;
        self.panda.selected_tag = None;
        self.panda.pinned_only = false;
        self.panda.archived_only = false;
        self.panda.trash = false;
        self.panda.trash_busy = false;
        self.panda.snapshot = None;
        self.panda.capture_syncing = false;
        self.panda.workspace_syncing = false;
        self.panda.captures_waiting = 0;
        self.panda.note_request = self.panda.note_request.wrapping_add(1);
        self.panda.todo_filter = "all".into();
        self.panda.search.clear();
        self.panda.search_token.fetch_add(1, Ordering::Relaxed);
        self.panda.global_search.clear();
        self.panda.notebooks.clear();
        self.panda.todos.clear();
        self.panda.memos.clear();
        self.panda_queue_ui("instance-changed");
    }

    pub fn panda_connect(&mut self, url: String, token: String) {
        self.panda_connect_instance(InstanceRequest { url, token, ..Default::default() });
    }

    pub fn panda_connect_instance(&mut self, request: InstanceRequest) {
        let url = match validate_url(&request.url) {
            Ok(url) => url,
            Err(error) => { self.panda.instance_status = error.into(); return; }
        };
        let switching = self.panda.server_url != url;
        if self.panda.instance_busy || (switching && !self.instance_can_leave()) { return; }
        self.panda.retry_connection = true;
        if !request.previous_url.is_empty() && request.previous_url != url
            && self.panda.server_profiles.iter().any(|row| row.url == url)
        {
            self.panda.instance_status = "That API URL already belongs to a saved instance.".into();
            return;
        }
        let name = if !request.name.trim().is_empty() { request.name.trim().to_owned() } else {
            self.panda.server_profiles.iter().find(|row| row.url == url).map(|row| row.name.clone())
                .unwrap_or_else(|| Url::parse(&url).ok().and_then(|parsed| parsed.host_str().map(str::to_owned)).unwrap_or_else(|| url.clone()))
        };
        let instance = Instance { url, name };
        self.panda.instance_busy = true;
        self.panda.instance_status = format!("Connecting to {}…", instance.name);
        if !self.panda.connected { self.panda.status = self.panda.instance_status.clone(); }
        thread::spawn(move || {
            let result = request.fetch(&instance);
            let previous = request.previous_url;
            let waiting = cache::queued_captures(&instance.url).len();
            bridge::update_from_worker(move |app, _| {
                let (api, snapshot, sync, new_token) = match result {
                    Ok(result) => result,
                    Err(error) => {
                        app.panda.instance_busy = false;
                        app.panda.instance_status = error.clone();
                        if !app.panda.connected { app.panda.status = error; }
                        return;
                    }
                };
                if switching && !app.instance_can_leave() {
                    app.panda.instance_busy = false;
                    return;
                }
                CONNECT_GENERATION.fetch_add(1, Ordering::Relaxed);
                *client().lock().unwrap_or_else(|e| e.into_inner()) = Some(api.clone());
                if switching {
                    app.clear_instance_workspace();
                } else {
                    app.panda.workspace_syncing = false;
                    app.panda.capture_syncing = false;
                }
                app.panda.connected = true;
                app.panda.loading = false;
                app.panda.server_url = instance.url.clone();
                let checkpoint = sync.checkpoint.clone();
                apply_workspace_sync(&mut app.panda, sync);
                app.panda.snapshot = Some(snapshot);
                app.panda.captures_waiting = waiting;
                app.panda_show_cached_view();
                app.panda_autosave();
                app.panda_sync_captures();
                app.panda.status = "Connected".into();
                app.panda.instance_status = format!("Connected to {}", instance.name);
                thread::spawn(move || {
                    let mut warning = None;
                    if new_token && let Err(error) = store_api_token(&instance.url, &api.token) {
                        warning = Some(format!("Could not save the API token: {error}"));
                    }
                    let _ = persist_sync_checkpoint(&instance.url, &checkpoint);
                    let profiles = update_profiles(|rows| {
                        rows.retain(|row| row.url != instance.url && row.url != previous);
                        rows.insert(0, instance);
                    });
                    bridge::update_from_worker(move |app, _| {
                        app.panda.instance_busy = false;
                        match profiles {
                            Ok(rows) => app.panda.server_profiles = rows,
                            Err(error) => warning = Some(format!("Could not save the instance: {error}")),
                        }
                        if let Some(message) = warning { app.panda.instance_status = message; }
                    });
                });
            });
        });
    }

    pub fn panda_rename_instance(&mut self, url: String, name: String) {
        let name = name.trim().to_owned();
        if self.panda.instance_busy || name.is_empty() { return; }
        self.panda.instance_busy = true;
        thread::spawn(move || {
            let result = update_profiles(|rows| {
                if let Some(row) = rows.iter_mut().find(|row| row.url == url) { row.name = name; }
            });
            bridge::update_from_worker(move |app, _| {
                app.panda.instance_busy = false;
                match result {
                    Ok(rows) => { app.panda.server_profiles = rows; app.panda.instance_status = "Instance renamed".into(); }
                    Err(error) => app.panda.instance_status = error,
                }
            });
        });
    }

    pub fn panda_remove_instance(&mut self, url: String) {
        if self.panda.instance_busy || (self.panda.connected && self.panda.server_url == url) { return; }
        self.panda.instance_busy = true;
        thread::spawn(move || {
            let result = update_profiles(|rows| rows.retain(|row| row.url != url));
            let warning = if result.is_ok() {
                match keyring::Entry::new(CREDENTIAL_SERVICE, &url).and_then(|entry| entry.delete_credential()) {
                    Ok(()) | Err(keyring::Error::NoEntry) => None,
                    Err(error) => Some(format!("Could not remove the saved API token: {error}")),
                }
            } else { None };
            bridge::update_from_worker(move |app, _| {
                app.panda.instance_busy = false;
                match result {
                    Ok(rows) => {
                        app.panda.server_profiles = rows;
                        if app.panda.server_url == url {
                            app.panda.server_url.clear();
                        }
                        app.panda.instance_status = warning.unwrap_or_else(|| "Instance removed".into());
                    }
                    Err(error) => app.panda.instance_status = error,
                }
            });
        });
    }

    pub fn panda_disconnect_instance(&mut self) {
        if self.panda.instance_busy || !self.panda.connected || !self.instance_can_leave() { return; }
        CONNECT_GENERATION.fetch_add(1, Ordering::Relaxed);
        *client().lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.clear_instance_workspace();
        self.panda.connected = false;
        self.panda.loading = false;
        self.panda.retry_connection = false;
        self.panda.status = "Connect to your Panda Server".into();
        self.panda.instance_status = "Disconnected".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_legacy_and_named_instances_without_duplicate_endpoints() {
        assert_eq!(
            instances(&json!({ "server_url": "https://notes.example.test/panda/" })),
            [Instance { url: "https://notes.example.test/panda/api/v1".into(), name: "notes.example.test".into() }]
        );
        assert_eq!(
            instances(&json!({
                "server_urls": ["https://notes.example.test/", "https://notes.example.test/api/v1"],
                "instance_names": { "https://notes.example.test/api/v1": "Personal" },
            })),
            [Instance { url: "https://notes.example.test/api/v1".into(), name: "Personal".into() }]
        );
    }

    #[test]
    fn credentials_are_kept_out_of_instance_urls() {
        assert!(validate_url("https://user:password@notes.example.test").is_err());
        assert!(validate_url("https://notes.example.test?token=secret").is_err());
        assert!(validate_url("file:///tmp/example").is_err());
        assert_eq!(validate_url("https://notes.example.test/panda/"), Ok("https://notes.example.test/panda/api/v1".into()));
    }
}
