//! Resolving a note whose local draft and the server version have diverged.
//!
//! The status line offers two choices: keep the local text and write it over the server
//! version, or drop the local draft and take the server's note. Both read the note afresh so
//! the decision is made against the version the server has *now*, not the one we had cached.

use super::{CONNECT_GENERATION, PandaApiError, client, runtime};
use crate::app::App;
use std::sync::atomic::Ordering;
use std::thread;

impl App {
    /// `keep_local`: write the local draft onto the current server version. Otherwise take the
    /// server's note and discard the local draft.
    pub fn panda_resolve_conflict(&mut self, keep_local: bool) {
        if !self.panda.conflict {
            return;
        }
        let Some(active) = self.panda.active.clone() else { return };
        let url = self.panda.server_url.clone();
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        let api = client().lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|api| api.base_url == url);
        self.panda.status = if keep_local { "Saving your version…".into() } else { "Loading the server version…".into() };
        thread::spawn(move || {
            let result = api
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| runtime().block_on(api.open_memo(&active.id)));
            crate::bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation
                    || app.panda.active.as_ref().is_none_or(|note| note.id != active.id)
                {
                    return;
                }
                match result {
                    Ok(remote) if keep_local => app.panda_rebase_local(&remote),
                    Ok(remote) => {
                        app.panda_take_remote(remote);
                    }
                    Err(error) => {
                        app.panda.status = format!("Could not resolve the conflict: {}", error.message);
                    }
                }
            });
        });
    }

    /// Rebase the local draft onto the server's version and write it: an ordinary save with the
    /// current etag now succeeds because the caller chose to overwrite the remote text.
    fn panda_rebase_local(&mut self, remote: &super::ActiveMemo) {
        self.panda_sync_from_editor();
        let Some(active) = self.panda.active.as_mut() else { return };
        active.etag = remote.etag.clone();
        active.revision = remote.revision;
        active.content_hash = remote.content_hash.clone();
        active.lease_id = remote.lease_id.clone();
        self.panda.conflict = false;
        self.panda.save_error = None;
        self.panda.status = "Saving your version…".into();
        // Records the draft again, this time based on the version we are overwriting.
        self.panda_edit();
        self.panda_autosave();
    }

    /// Take the server's note: the editor buffer follows it, and the stale draft is removed so
    /// the next start does not raise the same conflict.
    fn panda_take_remote(&mut self, remote: super::ActiveMemo) {
        self.panda_display_memo(remote, None);
        self.panda.conflict = false;
        self.panda.status = "Loaded the latest version of this note".into();
        super::local::clear_local_draft(self);
        self.panda_bind_editor_doc();
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::app::panda::ActiveMemo;
    use crate::config::Config;

    fn conflicting_app() -> App {
        let mut app = App::new(Config::default(), PathBuf::from("/p"), false, None);
        app.panda.server_url = "http://conflict-test.invalid".into();
        app.panda.active = Some(ActiveMemo {
            id: "memo-1".into(),
            title: Some("Local".into()),
            markdown: "server body".into(),
            etag: "1:old".into(),
            revision: 1,
            ..ActiveMemo::default()
        });
        app.panda.saved_title = "Saved".into();
        app.panda.saved_text = "server body".into();
        app.panda.draft_title = "Local".into();
        app.panda.draft_markdown = "local body".into();
        app.panda.conflict = true;
        app
    }

    fn remote() -> ActiveMemo {
        ActiveMemo {
            id: "memo-1".into(),
            title: Some("Remote".into()),
            markdown: "remote body".into(),
            etag: "2:new".into(),
            revision: 2,
            content_hash: "hash".into(),
            ..ActiveMemo::default()
        }
    }

    #[test]
    fn keeping_the_local_draft_rebases_it_onto_the_server_version() {
        let mut app = conflicting_app();
        app.panda_rebase_local(&remote());
        assert!(!app.panda.conflict);
        assert_eq!(app.panda.draft_markdown, "local body", "the local text is kept");
        assert_eq!(app.panda.active.as_ref().unwrap().etag, "2:new");
        assert_eq!(app.panda.active.as_ref().unwrap().revision, 2);
        assert_eq!(app.panda.save_error, None);
    }

    #[test]
    fn taking_the_server_version_drops_the_local_draft() {
        let mut app = conflicting_app();
        app.panda_take_remote(remote());
        assert!(!app.panda.conflict);
        assert_eq!(app.panda.draft_markdown, "remote body");
        assert_eq!(app.panda.saved_text, "remote body");
        assert_eq!(app.panda.active.as_ref().unwrap().etag, "2:new");
    }
}
