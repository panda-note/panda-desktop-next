//! Clipboard image upload and the private preview cache.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Mutex, atomic::Ordering},
    thread,
    time::SystemTime,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Client, Url, header};

use super::{CONNECT_GENERATION, client, load_api_token, resource_blob_url, runtime};
use crate::{app::App, bridge};

const MAX_ENTRY: usize = 24 * 1024 * 1024;
const MAX_CACHE: u64 = 128 * 1024 * 1024;
static CACHE_WRITE: Mutex<()> = Mutex::new(());

fn image_mime(mime: &str) -> bool {
    mime.strip_prefix("image/").is_some_and(|subtype| {
        !subtype.is_empty() && subtype.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    })
}

fn preview_data(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", STANDARD.encode(bytes))
}

fn cache_file(root: &Path, server: &str, url: &Url, token: &str) -> PathBuf {
    let mut key = DefaultHasher::new();
    (server, url.as_str(), token).hash(&mut key);
    root.join(format!("{:016x}.image", key.finish()))
}

fn image_cache() -> PathBuf {
    crate::config::state_dir().join("panda").join("image-cache")
}

fn cached_preview(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_ENTRY as u64 {
        return None;
    }
    let data = fs::read(path).ok()?;
    let separator = data.iter().position(|&b| b == b'\n')?;
    let mime = std::str::from_utf8(&data[..separator]).ok()?;
    let bytes = &data[separator + 1..];
    if !image_mime(mime) || bytes.is_empty() {
        return None;
    }
    let _ = file.set_modified(SystemTime::now());
    Some(preview_data(mime, bytes))
}

fn cache_image(path: &Path, mime: &str, bytes: &[u8]) {
    if mime.len() + bytes.len() + 1 > MAX_ENTRY || !image_mime(mime) || bytes.is_empty() {
        return;
    }
    let Ok(_guard) = CACHE_WRITE.lock() else { return };
    let Some(root) = path.parent() else { return };
    let mut data = Vec::with_capacity(mime.len() + bytes.len() + 1);
    data.extend_from_slice(mime.as_bytes());
    data.push(b'\n');
    data.extend_from_slice(bytes);
    if crate::services::io::write_atomic(path, &data).is_err() {
        return;
    }
    let Ok(files) = fs::read_dir(root) else { return };
    let mut entries: Vec<_> = files
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "image"))
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| (metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH), metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = entries.iter().map(|(_, size, _)| size).sum();
    entries.sort_unstable();
    for (_, size, old) in entries {
        if total <= MAX_CACHE {
            break;
        }
        if old != path && fs::remove_file(old).is_ok() {
            total -= size;
        }
    }
}

impl App {
    pub(in crate::app) fn panda_source_note(&self) -> bool {
        !self.panda.showing_todos
            && !self.panda.trash
            && self.is_panda_doc(self.ed.active)
            && self.panda.active.as_ref().is_some_and(|note| self.panda.editor_memo_id.as_ref() == Some(&note.id))
    }

    pub(crate) fn panda_fetch_image_data_url(server: &str, reference: &str) -> String {
        let Some(url) = resource_blob_url(server, reference) else { return String::new() };
        // The saved token is enough for a blob. A cached workspace has no live API client, so
        // build the request here instead of waiting for a connection that may never come.
        let token = client()
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .filter(|api| api.base_url == server)
            .map(|api| api.token.clone())
            .or_else(|| load_api_token(server).ok().flatten());
        let Some(token) = token else { return String::new() };
        let key = cache_file(&image_cache(), server, &url, &token);
        if let Some(image) = cached_preview(&key) {
            return image;
        }
        let Ok(http) = Client::builder()
            .redirect_policy(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .build()
        else {
            return String::new();
        };
        runtime()
            .block_on(async {
                let response = http.get(url).bearer_auth(&token).send().await.ok()?.error_for_status().ok()?;
                let mime = response.headers().get(header::CONTENT_TYPE)?.to_str().ok()?.split(';').next()?.trim().to_owned();
                if !image_mime(&mime) {
                    return None;
                }
                let cacheable = !response.headers().get(header::CACHE_CONTROL).and_then(|value| value.to_str().ok()).is_some_and(|value| {
                    value.split(',').any(|directive| directive.trim().eq_ignore_ascii_case("no-store"))
                });
                let bytes = response.bytes().await.ok()?;
                if bytes.is_empty() {
                    return None;
                }
                if cacheable {
                    cache_image(&key, &mime, &bytes);
                }
                Some(preview_data(&mime, &bytes))
            })
            .unwrap_or_default()
    }

    pub(in crate::app) fn panda_upload_clipboard_image(&mut self, data_url: String) {
        let Some(note) = self.panda.active.as_ref() else { return };
        let memo_id = note.id.clone();
        let server = self.panda.server_url.clone();
        let api = client().lock().ok().and_then(|guard| guard.clone()).filter(|api| api.base_url == server);
        let Some(api) = api.filter(|_| self.panda.connected) else {
            self.ed.error("Connect to Panda Server to paste an image");
            return;
        };
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        let version = self.ed.buf().version();
        let pos = self.ed.cursor();
        self.ed.message("Uploading image…");
        thread::spawn(move || {
            let result = (|| {
                let (header, encoded) = data_url.split_once(',').ok_or("Could not read the clipboard image")?;
                let mime = header.strip_prefix("data:").and_then(|mime| mime.strip_suffix(";base64")).filter(|mime| image_mime(mime))
                    .ok_or("Could not read the clipboard image format")?;
                let bytes = STANDARD.decode(encoded).map_err(|error| format!("Could not read the clipboard image: {error}"))?;
                let extension = match mime {
                    "image/jpeg" => "jpg",
                    "image/svg+xml" => "svg",
                    mime => mime.strip_prefix("image/").unwrap_or("png"),
                };
                let resource = runtime().block_on(api.upload_resource_bytes(&memo_id, &format!("clipboard-image.{extension}"), mime, bytes.clone()))
                    .map_err(|error| error.message)?;
                let url = resource_blob_url(&server, &resource.url).ok_or("The server returned an invalid image link")?;
                cache_image(&cache_file(&image_cache(), &server, &url, &api.token), mime, &bytes);
                Ok::<_, String>(format!("![Clipboard image]({url})"))
            })();
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                if app.panda.active.as_ref().is_none_or(|note| note.id != memo_id) || !app.panda_source_note() {
                    app.ed.error("The note changed before the image paste finished");
                    return;
                }
                let link = match result {
                    Ok(link) => link,
                    Err(error) => return app.ed.error(error),
                };
                let cursor = app.ed.cursor();
                let buf = &mut app.ed.doc_mut().buf;
                let unchanged = buf.version() == version;
                let (at, text) = if unchanged {
                    (pos, link)
                } else {
                    let at = buf.pos(buf.len_chars());
                    let len = buf.len_chars();
                    let gap = if len == 0 || buf.char_at(buf.pos(len - 1)) == Some('\n') { "" } else { "\n\n" };
                    (at, format!("{gap}{link}"))
                };
                buf.commit(cursor);
                buf.begin(cursor);
                let end = buf.insert(at, &text);
                buf.commit(end);
                if unchanged && cursor == pos {
                    app.ed.set_cursor(end);
                }
                app.edited();
                app.ed.message("Image pasted");
            });
        });
    }
}

#[cfg(test)]
#[path = "panda_images_tests.rs"]
mod tests;
