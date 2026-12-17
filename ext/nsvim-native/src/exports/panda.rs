//! Panda Desktop's server-backed notes workspace.

use std::thread;

use nsh_core::prelude::*;

use crate::app::App;
use crate::app::panda::instances::{Instance, InstanceRequest};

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
pub struct PandaSearchHit {
    pub id: String,
    pub title: String,
    pub notebook_id: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaGlobalSearch {
    pub query: String,
    pub results: Vec<PandaSearchHit>,
    /// Matching tasks, so a query finds todos as well as notes.
    pub todos: Vec<PandaTodo>,
    pub loading: bool,
    pub local_only: bool,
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

/// The editor's code font, so the preview sets its text in the same family, size and row
/// height: switching between editing and reading moves no line.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaEditorFont {
    pub family: String,
    pub size: f64,
    pub row_height: f64,
}

/// A text prompt the app asks for in its own window. The system dialog has no
/// text field on Windows, so prompts are shown as an in-app overlay instead.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaPrompt {
    pub seq: f64,
    pub title: String,
    pub description: String,
    pub value: String,
    pub confirm_label: String,
    pub cancel_label: String,
}

#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PandaViewState {
    pub confirm_permanent_delete: bool,
    /// Whether notes are formatted with comrak before a save (on by default).
    pub auto_format: bool,
    /// The editor's text, so the preview reads in the same type.
    pub editor_font: PandaEditorFont,
    pub journal_folder: String,
    pub show_menus: bool,
    pub server_url: String,
    pub server_profiles: Vec<Instance>,
    pub instance_busy: bool,
    pub instance_status: String,
    pub connected: bool,
    pub cached_workspace: bool,
    pub captures_waiting: f64,
    pub loading: bool,
    pub syncing: bool,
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
    pub todo_editor_doc_id: f64,
    pub todo_dirty: bool,
    pub todo_saving: bool,
    pub selected_notebook: String,
    pub tags: Vec<String>,
    pub selected_tag: String,
    pub pinned_only: bool,
    pub archived_only: bool,
    pub trash: bool,
    pub search: String,
    pub global_search: PandaGlobalSearch,
    pub showing_todos: bool,
    pub todo_composer_seq: f64,
    pub ui_command: String,
    pub ui_command_seq: f64,
    /// The vim buffer the Quick Capture window draws (`TextArea doc={…}`); 0 until it binds.
    pub capture_doc: f64,
    pub prompt: PandaPrompt,
    pub has_active_memo: bool,
    pub active_memo_id: String,
    pub active_notebook_id: String,
    pub active_title: String,
    pub active_tags: String,
    pub markdown: String,
    pub saving: bool,
    /// The current note's automatic save state.
    pub save_status: String,
    pub conflict: bool,
    /// Vim buffer id for Source edit (`TextArea doc={…}`); 0 when unbound.
    pub editor_doc_id: f64,
}

fn view(a: &App) -> PandaViewState {
    let p = &a.panda;
    PandaViewState {
        confirm_permanent_delete: p.confirm_permanent_delete,
        auto_format: p.auto_format,
        editor_font: PandaEditorFont {
            family: a.font_family.to_string(),
            size: a.cfg.font.size as f64,
            row_height: crate::geometry::row_height(a) as f64,
        },
        journal_folder: p.journal_folder.clone(),
        show_menus: a.cfg.ui.show_menus,
        server_url: p.server_url.clone(),
        server_profiles: p.server_profiles.clone(),
        instance_busy: p.instance_busy,
        instance_status: p.instance_status.clone(),
        connected: p.connected,
        cached_workspace: p.has_cached_workspace(),
        captures_waiting: p.captures_waiting as f64,
        loading: p.loading,
        syncing: p.syncing(),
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
            .filter(|m| p.selected_tag.as_ref().is_none_or(|tag| m.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))))
            .filter(|m| !p.pinned_only || m.is_pinned)
            .filter(|m| !p.archived_only || m.is_archived)
            .map(|m| PandaMemo {
                id: m.id.clone(),
                title: if p.active.as_ref().is_some_and(|note| note.id == m.id) && !p.draft_title.trim().is_empty() {
                    p.draft_title.clone()
                } else {
                    m.display_title().to_string()
                },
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
        active_todo_title: p.todo_draft.title.clone(),
        active_todo_note: p.todo_draft.note.clone(),
        active_todo_due_date: p.todo_draft.due_date.clone(),
        active_todo_priority: p.todo_draft.priority.clone(),
        active_todo_linked_memo_id: p.todo_draft.linked_memo_id.clone().unwrap_or_default(),
        todo_editor_doc_id: p.todo_editor_doc_id.unwrap_or_default() as f64,
        todo_dirty: a.panda_todo_dirty(),
        todo_saving: p.todo_saving.is_some(),
        selected_notebook: p.selected_notebook.clone().unwrap_or_default(),
        selected_tag: p.selected_tag.clone().unwrap_or_default(),
        pinned_only: p.pinned_only,
        archived_only: p.archived_only,
        trash: p.trash,
        search: p.search.clone(),
        global_search: PandaGlobalSearch {
            query: p.global_search.query.clone(),
            results: p
                .global_search
                .results
                .iter()
                .map(|memo| PandaSearchHit {
                    id: memo.id.clone(),
                    title: memo.display_title().to_owned(),
                    notebook_id: memo.notebook_id.clone(),
                    excerpt: memo.excerpt.clone(),
                })
                .collect(),
            loading: p.global_search.loading,
            local_only: p.global_search.local_only,
            todos: p
                .global_search
                .todos
                .iter()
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
        },
        showing_todos: p.showing_todos,
        todo_composer_seq: p.todo_composer_seq as f64,
        ui_command: p.ui_command.clone(),
        ui_command_seq: p.ui_command_seq as f64,
        capture_doc: p.capture_doc.map(|id| id as f64).unwrap_or(0.0),
        prompt: PandaPrompt {
            seq: p.ui_prompt.as_ref().map(|prompt| prompt.seq as f64).unwrap_or(0.0),
            title: p.ui_prompt.as_ref().map(|prompt| prompt.title.clone()).unwrap_or_default(),
            description: p.ui_prompt.as_ref().map(|prompt| prompt.description.clone()).unwrap_or_default(),
            value: p.ui_prompt.as_ref().map(|prompt| prompt.value.clone()).unwrap_or_default(),
            confirm_label: p.ui_prompt.as_ref().map(|prompt| prompt.confirm_label.clone()).unwrap_or_default(),
            cancel_label: p.ui_prompt.as_ref().map(|prompt| prompt.cancel_label.clone()).unwrap_or_default(),
        },
        has_active_memo: p.active.is_some(),
        active_memo_id: p.active.as_ref().map(|memo| memo.id.clone()).unwrap_or_default(),
        active_notebook_id: p.active.as_ref().map(|memo| memo.notebook_id.clone()).unwrap_or_default(),
        active_title: p.draft_title.clone(),
        active_tags: p.active.as_ref().map(|memo| memo.tags.join(", ")).unwrap_or_default(),
        markdown: p.draft_markdown.clone(),
        saving: p.saving,
        save_status: if !a.panda_has_unsaved_note() {
            "Saved"
        } else if p.conflict {
            "Sync conflict"
        } else if p.saving {
            "Syncing…"
        } else if a.panda_has_local_draft() {
            "Saved on this device"
        } else if p.save_error.is_some() {
            "Save failed"
        } else {
            "Saving…"
        }
        .into(),
        conflict: p.conflict,
        editor_doc_id: p.editor_doc_id.map(|id| id as f64).unwrap_or(0.0),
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

    /// Answers the in-app text prompt. `Some(text)` confirms with what was typed,
    /// `None` cancels. Ignored when no prompt is open.
    pub fn answer_prompt(text: Option<String>) {
        crate::bridge::send(move |s| s.answer_prompt(text));
    }

    /// Connect to a Panda Server API endpoint.
    pub fn connect(server_url: String, token: String) {
        crate::bridge::update(move |a, _| a.panda_connect(server_url, token));
    }

    /// Connect to an instance using an explicit credential or its saved token.
    pub fn connect_instance(previous_url: String, name: String, url: String, token: String, username: String, password: String) {
        crate::bridge::update(move |a, _| a.panda_connect_instance(InstanceRequest { previous_url, name, url, token, username, password }));
    }

    pub fn rename_instance(url: String, name: String) {
        crate::bridge::update(move |a, _| a.panda_rename_instance(url, name));
    }

    pub fn remove_instance(url: String) {
        crate::bridge::update(move |a, _| a.panda_remove_instance(url));
    }

    pub fn disconnect_instance() {
        crate::bridge::update(|a, _| a.panda_disconnect_instance());
    }

    /// Check whether the credential store has an API token for this instance.
    pub async fn has_saved_token(server_url: String) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (done, value) = tokio::sync::oneshot::channel();
            thread::spawn(move || {
                let _ = done.send(crate::app::panda::has_saved_api_token(&server_url));
            });
            value.await.unwrap_or(false)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = server_url;
            false
        }
    }

    /// Save the preference that asks before permanently deleting a note.
    pub fn set_confirm_permanent_delete(enabled: bool) {
        crate::bridge::update(move |a, _| a.panda_set_confirm_permanent_delete(enabled));
    }

    /// Turn the CommonMark format-on-save of notes on or off.
    pub fn set_auto_format(enabled: bool) {
        crate::bridge::update(move |a, _| a.panda_set_auto_format(enabled));
    }

    /// Save the notebook path that contains the year and month folders.
    pub fn set_journal_folder(path: String) {
        crate::bridge::update(move |a, _| a.panda_set_journal_folder(path));
    }

    /// Open or create the note for the local date.
    pub fn open_today() {
        crate::bridge::update(|a, _| a.panda_open_today());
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

    pub fn prompt_notebook() {
        crate::bridge::update(|app, tx| app.panda_prompt_notebook(String::new(), false, tx));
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

    /// Set the theme to an explicit `light` or `dark` mode and save it, as the leader's
    /// toggle does after reading the appearance actually shown (which may follow the OS).
    pub fn set_theme(mode: String) {
        let mode = if mode == "light" { "light" } else { "dark" };
        crate::bridge::update(move |a, _| {
            a.set_option("theme", mode);
            a.write_config();
        });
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

    /// Show the desktop context menu for a Panda workspace row.
    pub fn context_menu(target: String, id: String, x: f64, y: f64) {
        crate::bridge::update(move |app, tx| app.panda_context_menu(&target, id, (x as f32, y as f32), tx));
    }

    /// Shows the shared context menu for a rendered note.
    pub fn preview_menu(memo_id: String, selection: String, x: f64, y: f64) {
        crate::bridge::update(move |app, tx| app.panda_preview_menu(memo_id, selection, (x as f32, y as f32), tx));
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
    pub async fn quick_capture(markdown: String) -> Option<String> {
        let (reply, result) = tokio::sync::oneshot::channel();
        crate::bridge::update(move |a, _| a.panda_quick_capture(markdown, reply));
        result.await.unwrap_or_else(|_| Some("Quick capture could not be saved".into()))
    }

    /// Search notes by text.
    pub fn search(query: String) {
        crate::bridge::update(move |a, _| a.panda_search(query));
    }

    /// Search note titles and bodies across the current Panda instance.
    pub fn search_global(query: String) {
        crate::bridge::update(move |a, _| a.panda_search_global(query));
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

    /// Open the Todo workspace and focus its new-task field.
    pub fn compose_todo() {
        crate::bridge::update(|a, _| a.panda_compose_todo());
    }

    /// Search link targets across the current instance without changing the note list.
    pub async fn find_linked_notes(server: String, query: String) -> Option<Vec<PandaSearchHit>> {
        let (reply, result) = tokio::sync::oneshot::channel();
        crate::bridge::send(move |session| {
            if !session.read(|app| app.panda.connected && app.panda.server_url == server) {
                let _ = reply.send(None);
                return;
            }
            thread::spawn(move || {
                let matches = App::panda_find_linked_notes(&server, &query).map(|notes| {
                    notes
                        .into_iter()
                        .map(|memo| PandaSearchHit {
                            title: memo.display_title().to_owned(),
                            id: memo.id,
                            notebook_id: memo.notebook_id,
                            excerpt: memo.excerpt,
                        })
                        .collect()
                });
                let _ = reply.send(matches);
            });
        });
        result.await.ok().flatten()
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

    /// Open the task workspace on one task, even when the current filter would hide it.
    pub fn open_todo(todo_id: String) {
        crate::bridge::update(move |a, _| a.panda_open_todo(todo_id));
    }

    /// Change the selected task title draft.
    pub fn edit_todo_title(value: String) {
        crate::bridge::update(move |a, _| a.panda.todo_draft.title = value);
    }

    /// Change the selected task due date draft.
    pub fn edit_todo_due_date(value: String) {
        crate::bridge::update(move |a, _| a.panda.todo_draft.due_date = value);
    }

    /// Change the selected task priority draft.
    pub fn edit_todo_priority(value: String) {
        crate::bridge::update(move |a, _| a.panda.todo_draft.priority = value);
    }

    /// Change the selected task's linked note.
    pub fn edit_todo_linked_memo(server: String, todo: String, value: String) {
        crate::bridge::update(move |a, _| {
            if a.panda.server_url == server && a.panda.selected_todo.as_deref() == Some(todo.as_str()) && a.panda.todo_filter != "trash" {
                a.panda.todo_draft.linked_memo_id = (!value.is_empty()).then_some(value);
            }
        });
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

    /// Resolve a sync conflict: keep the local draft and write it over the server version, or
    /// discard it and take the server's note.
    pub fn resolve_conflict(keep_local: bool) {
        crate::bridge::update(move |a, _| a.panda_resolve_conflict(keep_local));
    }

    /// Update the active note's Markdown.
    pub fn edit(markdown: String) {
        crate::bridge::update(move |a, _| a.panda_set_markdown(markdown));
    }

    /// Update the active note's title.
    pub fn edit_title(title: String) {
        crate::bridge::update(move |a, _| a.panda_set_title(title));
    }

    /// Change the floating note's title only while it still refers to the open note.
    pub fn edit_floating_title(server_url: String, memo_id: String, title: String) {
        crate::bridge::update(move |a, _| {
            if a.panda.server_url == server_url && a.panda.active.as_ref().is_some_and(|memo| memo.id == memo_id) {
                a.panda_set_title(title);
            }
        });
    }

    /// Bind (or refresh) the vim buffer used for Source-mode memo editing.
    pub fn bind_editor() {
        crate::bridge::update(|a, _| a.panda_bind_editor_doc());
    }

    /// Bind the vim buffer the Quick Capture window draws. Call it when that window opens: it
    /// then draws `TextArea doc={state().captureDoc}` and the keys type into it.
    pub fn bind_capture() {
        crate::bridge::update(|a, _| a.panda_bind_capture());
    }

    /// What the Quick Capture window holds, as the editor has it now.
    pub async fn capture_text() -> String {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (done, text) = tokio::sync::oneshot::channel();
            crate::bridge::send(move |s| {
                let _ = done.send(s.read(|a| a.panda_capture_text()));
            });
            text.await.unwrap_or_default()
        }
        #[cfg(target_arch = "wasm32")]
        String::new()
    }

    /// Tell the editor whether the Quick Capture window has the keys: with them, they type the
    /// capture; without them, they type the note behind it.
    pub fn capture_focus(focused: bool) {
        crate::bridge::update(move |a, _| a.panda_capture_focus(focused));
    }

    /// Drop the capture buffer, so the next capture starts empty, and give the keys back to the
    /// note the workspace had open.
    pub fn close_capture() {
        crate::bridge::update(|a, _| a.panda_close_capture());
    }

    /// Load a private image from the local cache or the selected Panda instance.
    pub async fn fetch_image(server: String, url: String) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (done, wait) = tokio::sync::oneshot::channel();
            crate::bridge::send(move |session| {
                if !session.read(|app| app.panda.server_url == server) {
                    let _ = done.send(String::new());
                    return;
                }
                thread::spawn(move || {
                    let data = crate::app::App::panda_fetch_image_data_url(&server, &url);
                    let _ = done.send(data);
                });
            });
            wait.await.unwrap_or_default()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (server, url);
            String::new()
        }
    }
}
