//! The task detail draft and its Vim buffer.

use editor::buffer::Buffer;
use editor::editor::{Doc, KeyCode, KeyInput, Mode};

use super::{CONNECT_GENERATION, Ordering, PandaApiError, TodoRecord, bridge, client, runtime, thread};
use crate::app::App;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodoDraft {
    pub title: String,
    pub note: String,
    pub due_date: String,
    pub priority: String,
    pub linked_memo_id: Option<String>,
}

impl From<&TodoRecord> for TodoDraft {
    fn from(todo: &TodoRecord) -> Self {
        Self {
            title: todo.title.clone(),
            note: todo.note.clone(),
            due_date: todo.due_date.clone().unwrap_or_default(),
            priority: todo.priority.to_string(),
            linked_memo_id: todo.linked_memo_id.clone(),
        }
    }
}

impl App {
    pub fn panda_select_todo(&mut self, id: String) {
        if self.panda.selected_todo.as_ref() != Some(&id) {
            let Some(todo) = self.panda.todos.iter().find(|todo| todo.id == id) else { return };
            let draft = TodoDraft::from(todo);
            let deleted = todo.is_deleted;
            self.panda_clear_todo_selection();
            self.panda.todo_draft = if deleted { draft } else { self.panda.todo_drafts.remove(&id).unwrap_or(draft) };
            self.panda.selected_todo = Some(id);
        }
        if self.panda.showing_todos
            && self.panda.todo_editor_doc_id.is_none()
            && self.panda_selected_todo().is_some_and(|todo| !todo.is_deleted)
        {
            if self.is_vim() && self.ed.has_doc() && self.ed.mode != Mode::Normal {
                editor::vim::handle_key(&mut self.ed, KeyInput::plain(KeyCode::Esc));
            }
            // A task's note has no file either: name it so Markdown colours it, as notes do.
            let syntax = format!("task-{}.md", self.panda.selected_todo.as_deref().unwrap_or("draft"));
            let doc = Doc::new(Buffer::from_str(&self.panda.todo_draft.note).with_syntax(syntax));
            self.panda.todo_editor_doc_id = Some(doc.id);
            self.ed.docs.push(doc);
            self.ed.active = self.ed.docs.len() - 1;
            self.ed.mode = self.ed.rest_mode();
            self.apply_doc_opts();
        }
    }

    pub(crate) fn panda_selected_todo(&self) -> Option<&TodoRecord> {
        let id = self.panda.selected_todo.as_ref()?;
        self.panda.todos.iter().find(|todo| &todo.id == id)
    }

    pub(crate) fn panda_todo_dirty(&self) -> bool {
        self.panda_selected_todo().is_some_and(|todo| !todo.is_deleted && TodoDraft::from(todo) != self.panda.todo_draft)
    }

    pub(crate) fn is_todo_doc(&self, index: usize) -> bool {
        self.ed.docs.get(index).is_some_and(|doc| Some(doc.id) == self.panda.todo_editor_doc_id)
    }

    pub(super) fn panda_sync_todo_editor(&mut self) {
        if let Some(doc) = self.ed.docs.iter().find(|doc| Some(doc.id) == self.panda.todo_editor_doc_id) {
            self.panda.todo_draft.note = doc.buf.text();
        }
    }

    pub(super) fn panda_close_todo_editor(&mut self) {
        if self.is_vim() && self.is_todo_doc(self.ed.active) {
            editor::vim::handle_key(&mut self.ed, KeyInput::plain(KeyCode::Esc));
        }
        self.panda_sync_todo_editor();
        let id = self.panda.todo_editor_doc_id.take();
        if let Some(index) = self.ed.docs.iter().position(|doc| Some(doc.id) == id) {
            self.ed.close(index);
            self.ed.mode = self.ed.rest_mode();
            self.ed.cmd = None;
            self.apply_doc_opts();
        }
    }

    pub(crate) fn panda_clear_todo_selection(&mut self) {
        self.panda_close_todo_editor();
        let dirty = self.panda_todo_dirty();
        let draft = std::mem::take(&mut self.panda.todo_draft);
        if let Some(id) = self.panda.selected_todo.take()
            && dirty
        {
            self.panda.todo_drafts.insert(id, draft);
        }
    }

    pub fn panda_save_selected_todo(&mut self) {
        self.panda_sync_todo_editor();
        if !self.panda_todo_dirty() || self.panda.todo_saving.is_some() {
            return;
        }
        let Some(todo) = self.panda_selected_todo().cloned() else { return };
        let draft = self.panda.todo_draft.clone();
        if draft.title.trim().is_empty() {
            self.panda.status = "Task title cannot be empty".into();
            return;
        }
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        self.panda.todo_saving = Some(todo.id.clone());
        thread::spawn(move || {
            let due = draft.due_date.trim();
            let priority = draft.priority.parse::<i64>().unwrap_or(todo.priority).clamp(0, 3);
            let result = client()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .filter(|_| CONNECT_GENERATION.load(Ordering::Relaxed) == generation)
                .ok_or_else(|| PandaApiError { message: "Connect to Panda Server first".into(), revision_conflict: false })
                .and_then(|api| {
                    runtime().block_on(api.update_todo(
                        &todo,
                        draft.title.trim(),
                        &draft.note,
                        (!due.is_empty()).then_some(due),
                        priority,
                        draft.linked_memo_id.as_deref(),
                    ))
                });
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                app.panda.todo_saving = None;
                match result {
                    Ok(updated) => app.panda_accept_saved_todo(updated, &draft),
                    Err(error) => app.panda.status = error.message,
                }
            });
        });
    }

    fn panda_accept_saved_todo(&mut self, updated: TodoRecord, submitted: &TodoDraft) {
        if self.panda.selected_todo.as_ref() == Some(&updated.id) && self.panda.todo_draft == *submitted {
            self.panda.todo_draft = TodoDraft::from(&updated);
            if let Some(doc) = self.ed.docs.iter_mut().find(|doc| Some(doc.id) == self.panda.todo_editor_doc_id)
                && doc.buf.text() == updated.note
            {
                doc.buf.mark_saved(doc.buf.version(), None);
            }
        }
        if self.panda.todo_drafts.get(&updated.id) == Some(submitted) {
            self.panda.todo_drafts.remove(&updated.id);
        }
        if let Some(item) = self.panda.todos.iter_mut().find(|item| item.id == updated.id) {
            *item = updated;
        }
        self.panda.status = "Task saved".into();
    }
}
