use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use super::panda::{LocalDraft, draft_path};
use crate::bridge;

pub(super) enum Job {
    Write { url: String, id: String, revision: u64, draft: LocalDraft },
    Clear { url: String, id: String, draft: LocalDraft },
    /// The user chose the server's version: drop every draft for this note, including one
    /// still waiting to be written.
    Discard { url: String, id: String },
    Flush(u64),
}

pub(super) fn start() -> Sender<Job> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || run(receive));
    send
}

fn run(receive: Receiver<Job>) {
    let mut pending = HashMap::new();
    let mut retry_on_input = false;
    let mut batch_started = None;
    loop {
        if !retry_on_input && batch_started.is_some_and(|start: Instant| start.elapsed() >= Duration::from_secs(1)) {
            retry_on_input = flush(&mut pending).is_err();
            batch_started = None;
        }
        let job = if pending.is_empty() || retry_on_input {
            receive.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            receive.recv_timeout(Duration::from_millis(400))
        };
        match job {
            Ok(Job::Write { url, id, revision, draft }) => {
                pending.insert((url, id), (revision, draft));
                batch_started.get_or_insert_with(Instant::now);
                retry_on_input = false;
            }
            Ok(Job::Clear { url, id, draft }) => {
                let key = (url, id);
                if pending.get(&key).is_some_and(|(_, current)| *current == draft) {
                    pending.remove(&key);
                }
                if let Some(path) = draft_path(&key.0, &key.1)
                    && std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<LocalDraft>(&bytes).ok()).as_ref() == Some(&draft)
                {
                    let _ = std::fs::remove_file(path);
                }
            }
            Ok(Job::Discard { url, id }) => {
                let key = (url, id);
                pending.remove(&key);
                if let Some(path) = draft_path(&key.0, &key.1) {
                    let _ = std::fs::remove_file(path);
                }
            }
            Ok(Job::Flush(revision)) => {
                let result = flush(&mut pending);
                batch_started = None;
                retry_on_input = result.is_err();
                bridge::update_from_worker(move |app, tx| app.panda_drafts_flushed(revision, result, tx));
            }
            Err(RecvTimeoutError::Timeout) => {
                retry_on_input = flush(&mut pending).is_err();
                batch_started = None;
            }
            Err(RecvTimeoutError::Disconnected) => {
                let _ = flush(&mut pending);
                break;
            }
        }
    }
}

fn flush(pending: &mut HashMap<(String, String), (u64, LocalDraft)>) -> Result<(), String> {
    let mut failure = None;
    pending.retain(|(url, id), (revision, draft)| {
        let result = (|| {
            let path = draft_path(url, id).ok_or_else(|| std::io::Error::other("No local draft path"))?;
            let bytes = serde_json::to_vec(draft).map_err(std::io::Error::other)?;
            crate::services::io::write_atomic(&path, &bytes)
        })().map_err(|error| error.to_string());
        if let Err(error) = &result {
            failure = Some(error.clone());
        }
        let id = id.clone();
        let revision = *revision;
        let keep = result.is_err();
        bridge::update_from_worker(move |app, _| app.panda_draft_written(&id, revision, result));
        keep
    });
    failure.map_or(Ok(()), Err)
}
