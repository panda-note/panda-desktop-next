//! Panda Desktop's server-backed notes workspace.

use nsh_core::prelude::*;

use crate::app::App;

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaNotebook {
    pub id: String,
    pub parent_id: String,
    pub name: String,
    pub depth: i32,
    pub sort_order: i32,
    pub memo_count: i64,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaMemo {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub updated_at: String,
    pub is_pinned: bool,
    pub is_deleted: bool,
    pub is_archived: bool,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaTodo {
    pub id: String,
    pub title: String,
    pub completed: bool,
    pub due_date: String,
    pub priority: i64,
    pub note: String,
    pub linked_memo_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaViewState {
    pub confirm_permanent_delete: bool,
    pub server_url: String,
    pub server_profiles: Vec<String>,
    pub connected: bool,
    pub loading: bool,
    pub status: String,
    pub notebooks: Vec<PandaNotebook>,
    pub memos: Vec<PandaMemo>,
    pub todos: Vec<PandaTodo>,
    pub todo_filter: String,
    pub active_todo_id: String,
    pub active_todo_title: String,
    pub active_todo_note: String,
    pub active_todo_due_date: String,
    pub active_todo_priority: String,
    pub active_todo_linked_memo_id: String,
    pub selected_notebook: String,
    pub tags: Vec<String>,
    pub selected_tag: String,
    pub pinned_only: bool,
    pub archived_only: bool,
    pub trash: bool,
    pub search: String,
    pub showing_todos: bool,
    pub has_active_memo: bool,
    pub active_memo_id: String,
    pub active_notebook_id: String,
    pub active_title: String,
    pub active_tags: String,
    pub markdown: String,
    pub saving: bool,
    pub conflict: bool,
}

fn view(a: &App) -> PandaViewState {
    let p = &a.panda;
    PandaViewState {
        confirm_permanent_delete: p.confirm_permanent_delete,
        server_url: p.server_url.clone(),
        server_profiles: p.server_profiles.clone(),
        connected: p.connected,
        loading: p.loading,
        status: p.status.clone(),
        notebooks: p
            .notebooks
            .iter()
            .map(|n| PandaNotebook {
                id: n.id.clone(),
                parent_id: n.parent_id.clone().unwrap_or_default(),
                name: n.name.clone(),
                depth: n.depth,
                sort_order: n.sort_order,
                memo_count: n.memo_count,
            })
            .collect(),
        memos: p
            .memos
            .iter()
            .filter(|m| p.selected_tag.as_ref().is_none_or(|tag| m.tags.contains(tag)))
            .filter(|m| !p.pinned_only || m.is_pinned)
            .filter(|m| !p.archived_only || m.is_archived)
            .map(|m| PandaMemo {
                id: m.id.clone(),
                title: m.display_title().to_string(),
                excerpt: m.excerpt.clone(),
                updated_at: m.updated_at.clone(),
                is_pinned: m.is_pinned,
                is_deleted: m.is_deleted,
                is_archived: m.is_archived,
            })
            .collect(),
        tags: p.memos.iter().flat_map(|m| m.tags.iter().cloned()).collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        todos: p
            .todos
            .iter()
            .filter(|todo| p.todo_filter == "trash" || !todo.is_deleted)
            .map(|todo| PandaTodo {
                id: todo.id.clone(),
                title: todo.title.clone(),
                completed: todo.status == "completed",
                due_date: todo.due_date.clone().unwrap_or_default(),
                priority: todo.priority,
                note: todo.note.clone(),
                linked_memo_id: todo.linked_memo_id.clone().unwrap_or_default(),
            })
            .collect(),
        todo_filter: p.todo_filter.clone(),
        active_todo_id: p.selected_todo.clone().unwrap_or_default(),
        active_todo_title: p.todo_title_draft.clone(),
        active_todo_note: p.todo_note_draft.clone(),
        active_todo_due_date: p.todo_due_date_draft.clone(),
        active_todo_priority: p.todo_priority_draft.clone(),
        active_todo_linked_memo_id: p.todo_linked_memo_draft.clone().unwrap_or_default(),
        selected_notebook: p.selected_notebook.clone().unwrap_or_default(),
        selected_tag: p.selected_tag.clone().unwrap_or_default(),
        pinned_only: p.pinned_only,
        archived_only: p.archived_only,
        trash: p.trash,
        search: p.search.clone(),
        showing_todos: p.showing_todos,
        has_active_memo: p.active.is_some(),
        active_memo_id: p.active.as_ref().map(|memo| memo.id.clone()).unwrap_or_default(),
        active_notebook_id: p.active.as_ref().map(|memo| memo.notebook_id.clone()).unwrap_or_default(),
        active_title: p.draft_title.clone(),
        active_tags: p.active.as_ref().map(|memo| memo.tags.join(", ")).unwrap_or_default(),
        markdown: p.draft_markdown.clone(),
        saving: p.saving,
        conflict: p.conflict,
    }
}

#[module]
/// Panda Server notes and tasks workspace API.
pub struct Panda;

#[module]
impl Panda {
    /// Subscribe to workspace state changes.
    pub fn on_change(#[args(state)] listener: Callback<PandaViewState>) -> Stop {
        crate::bridge::subscribe(view, listener)
    }

    /// Connect to a Panda Server API endpoint.
    pub fn connect(server_url: String, token: String) {
        crate::bridge::update(move |a, _| a.panda_connect(server_url, token));
    }

    /// Save the preference that asks before permanently deleting a note.
    pub fn set_confirm_permanent_delete(enabled: bool) {
        crate::bridge::update(move |a, _| a.panda_set_confirm_permanent_delete(enabled));
    }

    /// Select a notebook, or all notes when the id is empty.
    pub fn filter_notebook(notebook_id: String) {
        crate::bridge::update(move |a, _| a.panda_filter_notebook((!notebook_id.is_empty()).then_some(notebook_id)));
    }

    /// Refresh the visible notes list from Panda Server.
    pub fn refresh() {
        crate::bridge::update(|a, _| a.panda_refresh());
    }

    /// Create a notebook with the given name.
    pub fn create_notebook(name: String, parent_id: String) {
        crate::bridge::update(move |a, _| a.panda_create_notebook(name, parent_id));
    }

    /// Rename a notebook.
    pub fn rename_notebook(notebook_id: String, name: String) {
        crate::bridge::update(move |a, _| a.panda_rename_notebook(notebook_id, name));
    }

    /// Move a notebook up or down among its siblings.
    pub fn move_notebook(notebook_id: String, direction: i32) {
        crate::bridge::update(move |a, _| a.panda_move_notebook(notebook_id, direction));
    }

    /// Delete an empty notebook. The server protects the inbox and notebooks with notes.
    pub fn delete_notebook(notebook_id: String) {
        crate::bridge::update(move |a, _| a.panda_delete_notebook(notebook_id));
    }

    /// Select a note tag filter, or clear it when the tag is empty.
    pub fn filter_tag(tag: String) {
        crate::bridge::update(move |a, _| a.panda_filter_tag((!tag.is_empty()).then_some(tag)));
    }

    /// Show only pinned notes when true.
    pub fn show_pinned(show: bool) {
        crate::bridge::update(move |a, _| a.panda_show_pinned(show));
    }

    /// Show or hide the archived notes filter.
    pub fn show_archived(show: bool) {
        crate::bridge::update(move |a, _| a.panda_show_archived(show));
    }

    /// Show or hide the notes trash.
    pub fn show_trash(show: bool) {
        crate::bridge::update(move |a, _| a.panda_show_trash(show));
    }

    /// Save the note's comma-separated tags.
    pub fn update_tags(tags: String) {
        crate::bridge::update(move |a, _| a.panda_update_tags(tags));
    }

    /// Move a note into the server trash.
    pub fn trash_memo(memo_id: String) {
        crate::bridge::update(move |a, _| a.panda_trash_memo(memo_id));
    }

    /// Permanently delete a note already in trash.
    pub fn delete_memo_permanently(memo_id: String) {
        crate::bridge::update(move |a, _| a.panda_delete_memo_permanently(memo_id));
    }

    /// Restore a note from the server trash.
    pub fn restore_memo(memo_id: String) {
        crate::bridge::update(move |a, _| a.panda_restore_memo(memo_id));
    }

    /// Move the active note to a notebook.
    pub fn move_memo(notebook_id: String) {
        crate::bridge::update(move |a, _| a.panda_move_memo(notebook_id));
    }

    /// Upload an attachment and insert its link in the active note.
    pub fn upload_attachment(path: String) {
        crate::bridge::update(move |a, _| a.panda_upload_attachment(path));
    }

    /// Upload an image data URL from the system clipboard and insert its Markdown link.
    pub fn upload_clipboard_image(data_url: String) {
        crate::bridge::update(move |a, _| a.panda_upload_clipboard_image(data_url));
    }

    /// Open a note for editing.
    pub fn open_memo(memo_id: String) {
        crate::bridge::update(move |a, _| a.panda_open_memo(memo_id));
    }

    /// Create a note in the selected notebook.
    pub fn create_memo() {
        crate::bridge::update(|a, _| a.panda_create_memo());
    }

    /// Save a short note directly to the selected or default notebook.
    pub fn quick_capture(title: String, markdown: String) {
        crate::bridge::update(move |a, _| a.panda_quick_capture(title, markdown));
    }

    /// Search notes by text.
    pub fn search(query: String) {
        crate::bridge::update(move |a, _| a.panda_search(query));
    }

    /// Pin or unpin a note.
    pub fn toggle_pin(memo_id: String) {
        crate::bridge::update(move |a, _| a.panda_toggle_pin(memo_id));
    }

    /// Archive or unarchive a note.
    pub fn toggle_archive(memo_id: String) {
        crate::bridge::update(move |a, _| a.panda_toggle_archive(memo_id));
    }

    /// Show or hide the task workspace.
    pub fn show_todos(show: bool) {
        crate::bridge::update(move |a, _| a.panda_show_todos(show));
    }

    /// Filter tasks by server-supported status.
    pub fn filter_todos(filter: String) {
        crate::bridge::update(move |a, _| a.panda_filter_todos(filter));
    }

    /// Add a task.
    pub fn add_todo(title: String) {
        crate::bridge::update(move |a, _| a.panda_add_todo(title));
    }

    /// Complete or reopen a task.
    pub fn toggle_todo(todo_id: String) {
        crate::bridge::update(move |a, _| a.panda_toggle_todo(todo_id));
    }

    /// Select a task to edit its details.
    pub fn select_todo(todo_id: String) {
        crate::bridge::update(move |a, _| a.panda_select_todo(todo_id));
    }

    /// Change the selected task title draft.
    pub fn edit_todo_title(value: String) {
        crate::bridge::update(move |a, _| a.panda_edit_todo_title(value));
    }

    /// Change the selected task note draft.
    pub fn edit_todo_note(value: String) {
        crate::bridge::update(move |a, _| a.panda_edit_todo_note(value));
    }

    /// Change the selected task due date draft.
    pub fn edit_todo_due_date(value: String) {
        crate::bridge::update(move |a, _| a.panda_edit_todo_due_date(value));
    }

    /// Change the selected task priority draft.
    pub fn edit_todo_priority(value: String) {
        crate::bridge::update(move |a, _| a.panda_edit_todo_priority(value));
    }

    /// Change the selected task's linked note.
    pub fn edit_todo_linked_memo(value: String) {
        crate::bridge::update(move |a, _| a.panda_edit_todo_linked_memo(value));
    }

    /// Save task title, note, due date, and priority.
    pub fn save_todo() {
        crate::bridge::update(|a, _| a.panda_save_selected_todo());
    }

    /// Restore a task from trash.
    pub fn restore_todo(todo_id: String) {
        crate::bridge::update(move |a, _| a.panda_restore_todo(todo_id));
    }

    /// Move a task to the server trash.
    pub fn trash_todo(todo_id: String) {
        crate::bridge::update(move |a, _| a.panda_trash_todo(todo_id));
    }

    /// Update the active note's Markdown.
    pub fn edit(markdown: String) {
        crate::bridge::update(move |a, _| a.panda_set_markdown(markdown));
    }

    /// Update the active note's title.
    pub fn edit_title(title: String) {
        crate::bridge::update(move |a, _| a.panda_set_title(title));
    }
}
