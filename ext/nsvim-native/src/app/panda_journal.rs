//! Open the note for the local date under the configured Journal path.

use chrono::{Datelike, Local, NaiveDate};

use crate::app::App;

use super::{CONNECT_GENERATION, NotebookRecord, Ordering, PandaApi, PandaApiError, bridge, client, persist_preference, runtime, thread};

impl App {
    pub fn panda_set_journal_folder(&mut self, path: String) {
        let path = journal_root(&path);
        if path.is_empty() {
            self.panda.status = "Enter a Journal folder".into();
            return;
        }
        match persist_preference("journal_folder", path.clone().into()) {
            Ok(()) => {
                self.panda.journal_folder = path;
                self.panda.status = "Journal folder saved".into();
            }
            Err(error) => self.panda.status = format!("Could not save Journal folder: {error}"),
        }
    }

    pub fn panda_open_today(&mut self) {
        if self.panda.journal_pending {
            return;
        }
        let api = client().lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(api) = api.filter(|_| self.panda.connected) else {
            self.panda_queue_ui("instance");
            return;
        };
        let root = self.panda.journal_folder.clone();
        let today = Local::now().date_naive();
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        self.panda.journal_pending = true;
        self.panda.status = "Opening today’s journal…".into();
        thread::spawn(move || {
            let result = runtime().block_on(api.today_journal(&root, today));
            bridge::update_from_worker(move |app, _| {
                app.panda.journal_pending = false;
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                let (path, notebook_id, memo_id) = match result {
                    Ok(journal) => journal,
                    Err(error) => {
                        app.panda.status = format!("Could not open today’s journal: {}", error.message);
                        return;
                    }
                };
                for folder in path {
                    if !app.panda.notebooks.iter().any(|known| known.id == folder.id) {
                        app.panda.notebooks.push(folder);
                    }
                }
                if app.panda.showing_todos {
                    app.panda_show_todos(false);
                }
                app.panda.search.clear();
                app.panda_filter_notebook(Some(notebook_id));
                app.panda_queue_ui("today-journal");
                if !app.panda.active.as_ref().is_some_and(|memo| memo.id == memo_id) {
                    app.panda_open_memo(memo_id);
                }
            });
        });
    }
}

impl PandaApi {
    async fn today_journal(&self, root: &str, date: NaiveDate) -> Result<(Vec<NotebookRecord>, String, String), PandaApiError> {
        let (folders, title) = journal_location(root, date);
        let mut all = self.list_notebooks().await?;
        let mut path = Vec::new();
        let mut parent = None;
        for name in folders {
            let folder = match all.iter().position(|row| row.name == name && row.parent_id == parent) {
                Some(index) => all.swap_remove(index),
                None => self.create_notebook(&name, parent.as_deref()).await?,
            };
            parent = Some(folder.id.clone());
            path.push(folder);
        }
        let notebook_id = parent.expect("journal path includes the year and month");
        let existing = self.list_memos(Some(&notebook_id), Some(&title), false).await?;
        let memo_id = match existing.into_iter().find(|row| row.title.as_deref() == Some(title.as_str())) {
            Some(note) => note.id,
            None => self.create_memo(&notebook_id, &title, "").await?.id,
        };
        Ok((path, notebook_id, memo_id))
    }
}

fn journal_root(raw: &str) -> String {
    raw.split(['/', '\\'])
        .map(str::trim)
        .filter(|segment| !matches!(*segment, "" | "." | ".."))
        .collect::<Vec<_>>()
        .join("/")
}

fn journal_location(root: &str, date: NaiveDate) -> (Vec<String>, String) {
    let folders = root
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .chain([format!("{:04}", date.year()), format!("{:02}", date.month())])
        .collect();
    (folders, date.format("%Y%m%d").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;

    use serde_json::{Value, json};

    #[test]
    fn daily_note_uses_the_full_year_and_padded_month_and_day() {
        let root = journal_root(r" Work\ Journal / ");
        let (folders, title) = journal_location(&root, NaiveDate::from_ymd_opt(2026, 1, 4).unwrap());
        assert_eq!(folders, ["Work", "Journal", "2026", "01"]);
        assert_eq!(title, "20260104");
    }

    #[test]
    fn opening_today_twice_reuses_the_memo() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/v1", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let mut notebooks = vec![folder("root", None, "Journal", 0)];
            let mut memos = Vec::new();
            for stream in listener.incoming().take(7) {
                let mut stream = stream.unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let (method, url, body) = request(&mut stream);
                let response = match (method.as_str(), url.split('?').next().unwrap()) {
                    ("GET", "/api/v1/notebooks") => json!({ "items": notebooks }),
                    ("POST", "/api/v1/notebooks") => {
                        let (title, parent, id, depth) = match notebooks.len() {
                            1 => ("2026", "root", "year", 1),
                            2 => ("12", "year", "month", 2),
                            _ => panic!("duplicate journal folder"),
                        };
                        assert_eq!(body, json!({ "name": title, "parent_id": parent, "protocol_version": super::super::PROTOCOL_VERSION }));
                        let row = folder(id, Some(parent), title, depth);
                        notebooks.push(row.clone());
                        row
                    }
                    ("GET", "/api/v1/memos") => {
                        assert!(url.contains("notebook_id=month") && url.contains("q=20261204"));
                        json!({ "items": memos })
                    }
                    ("POST", "/api/v1/memos") => {
                        assert!(memos.is_empty(), "duplicate daily memo");
                        assert_eq!(body["title"], "20261204");
                        assert_eq!(body["notebook_id"], "month");
                        let row = json!({
                            "id": "today", "title": "20261204", "notebook_id": "month", "excerpt": "",
                            "updated_at": "", "revision": 1, "content_hash": "", "etag": "v1"
                        });
                        memos.push(row.clone());
                        json!({ "summary": row })
                    }
                    _ => panic!("unexpected request {method} {url}"),
                }
                .to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}", response.len()).unwrap();
            }
        });
        let api = PandaApi::new(url, "fixture".into());
        let date = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        for _ in 0..2 {
            let (_, notebook, memo) = runtime().block_on(api.today_journal("Journal", date)).unwrap();
            assert_eq!((notebook.as_str(), memo.as_str()), ("month", "today"));
        }
        server.join().unwrap();
    }

    fn folder(id: &str, parent: Option<&str>, name: &str, depth: u32) -> Value {
        json!({ "id": id, "parent_id": parent, "name": name, "depth": depth, "sort_order": 0, "memo_count": 0 })
    }

    fn request(stream: &mut TcpStream) -> (String, String, Value) {
        let mut reader = BufReader::new(stream);
        let mut start = String::new();
        reader.read_line(&mut start).unwrap();
        let mut words = start.split_whitespace();
        let method = words.next().unwrap().to_owned();
        let url = words.next().unwrap().to_owned();
        let mut length = 0;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        (method, url, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }
}
