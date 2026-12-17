//! Native context menus for the notes workspace.

use std::collections::{HashMap, HashSet};

use super::App;
use super::fx::{Confirm, PopupItem, PopupMenu, Role, Tx};
use super::panda::NotebookRecord;
use super::panda::trash::TrashKind;

fn item(id: &str, label: &str) -> PopupItem {
    PopupItem::new(id, label.into())
}

impl App {
    pub(super) fn panda_prompt_note_title(&mut self, tx: &mut Tx) {
        let Some(id) = self.panda.active.as_ref().map(|note| note.id.clone()) else { return };
        let server = self.panda.server_url.clone();
        // The title already says what the field is; a second label above the input is noise.
        let dialog =
            Confirm::new("Rename note", "").button("ok", "Rename", Role::Default).button("cancel", "Cancel", Role::Cancel);
        tx.prompt(dialog, self.panda.draft_title.clone(), move |app, result, _| {
            if let Ok(Some(title)) = result
                && app.panda.server_url == server
                && app.panda.active.as_ref().is_some_and(|note| note.id == id)
            {
                app.panda_set_title(title.trim().to_owned());
            }
        });
    }

    pub fn panda_preview_menu(&mut self, memo_id: String, selection: String, at: (f32, f32), tx: &mut Tx) {
        if self.panda.active.as_ref().is_none_or(|memo| memo.id != memo_id) {
            return;
        }
        let mut menu = PopupMenu::new().item(item("copy", "Copy").enabled(!selection.is_empty()));
        if !self.panda.trash {
            menu = menu.separator().item(item("edit", "Edit note"));
        }
        tx.popup_menu(menu, at, move |app, pick, tx| match pick {
            Some("copy") if !selection.is_empty() => tx.copy(selection),
            Some("edit") if app.panda.active.as_ref().is_some_and(|memo| memo.id == memo_id) => app.panda_queue_ui("preview"),
            _ => {}
        });
    }

    pub fn panda_context_menu(&mut self, target: &str, id: String, at: (f32, f32), tx: &mut Tx) {
        let more = target == "note-more";
        let target = match (target, id.as_str()) {
            ("note-more", _) => "note",
            ("notes", "trash") => "note-trash",
            ("notes", "") if self.panda.trash => "note-trash",
            ("tasks", "trash") => "task-trash",
            ("tasks", "") if self.panda.todo_filter == "trash" => "task-trash",
            _ => target,
        };
        let menu = match target {
            "notebook" => self.notebook_context(&id),
            "note" if more => self.note_more_context(&id),
            "note" => self.note_context(&id),
            "task" => self.task_context(&id),
            "note-trash" | "task-trash" => Some(trash_context(self.panda.connected, self.panda.trash_busy)),
            "notes" | "tasks" => Some(self.list_context(target == "tasks", &id)),
            _ => None,
        };
        let Some(menu) = menu else { return };
        let target = target.to_string();
        let instance = self.panda.server_url.clone();
        tx.popup_menu(menu, at, move |app, action, tx| {
            if app.panda.server_url == instance
                && let Some(action) = action
            {
                app.panda_context_pick(&target, id, action, tx);
            }
        });
    }

    fn list_context(&self, tasks: bool, filter: &str) -> PopupMenu {
        if !self.panda.connected {
            return PopupMenu::new().item(item("instance", "Instance settings…"));
        }
        let mut menu = PopupMenu::new();
        if !filter.is_empty() {
            menu = menu.item(item("open-filter", "Open view"));
        }
        if tasks {
            if self.panda.todo_filter != "trash" {
                menu = menu.item(item("new-task", "New task"));
            }
        } else {
            if !self.panda.trash {
                menu = menu.item(item("new-note", "New note").enabled(!self.panda.notebooks.is_empty()));
            }
            menu = menu.item(item("new-notebook", "New notebook…"));
        }
        menu.item(item("refresh", "Refresh"))
    }

    fn notebook_context(&self, id: &str) -> Option<PopupMenu> {
        let notebook = self.panda.notebooks.iter().find(|row| row.id == id)?;
        let mut siblings: Vec<_> = self.panda.notebooks.iter().filter(|row| row.parent_id == notebook.parent_id).collect();
        siblings.sort_by(|a, b| (a.sort_order, &a.name).cmp(&(b.sort_order, &b.name)));
        let index = siblings.iter().position(|row| row.id == id)?;
        let can_delete = notebook.slug.as_deref() != Some("inbox")
            && notebook.memo_count == 0
            && !self.panda.notebooks.iter().any(|row| row.parent_id.as_deref() == Some(id));
        Some(
            PopupMenu::new()
                .item(item("open", "Open notebook"))
                .item(item("new-note", "New note here"))
                .item(item("new-notebook", "New subfolder…"))
                .separator()
                .item(item("rename", "Rename…"))
                .item(item("move-up", "Move up").enabled(index > 0))
                .item(item("move-down", "Move down").enabled(index + 1 < siblings.len()))
                .item(item("copy-title", "Copy notebook name"))
                .separator()
                .item(item("delete-notebook", "Delete notebook…").enabled(can_delete)),
        )
    }

    fn note_context(&self, id: &str) -> Option<PopupMenu> {
        let note = self.panda.memos.iter().find(|row| row.id == id)?;
        let menu = PopupMenu::new().item(item("open", "Open note")).item(item("copy-title", "Copy note title")).separator();
        if note.is_deleted || self.panda.trash {
            return Some(menu.item(item("restore", "Restore note")).item(item("delete-note", "Delete permanently…")));
        }
        let destinations = notebook_destinations(&self.panda.notebooks, &note.notebook_id);
        let has_destinations = !destinations.items.is_empty();
        Some(
            menu.item(item("rename", "Rename note…"))
                .item(item("pin", if note.is_pinned { "Unpin note" } else { "Pin note" }))
                .item(item("archive", if note.is_archived { "Unarchive note" } else { "Archive note" }))
                .item(PopupItem::submenu("Move to notebook".into(), destinations).enabled(has_destinations))
                .separator()
                .item(item("trash", "Move to trash")),
        )
    }

    fn note_more_context(&self, id: &str) -> Option<PopupMenu> {
        let listed = self.panda.memos.iter().find(|note| note.id == id);
        let active = self.panda.active.as_ref().filter(|note| note.id == id);
        let notebook_id = listed.map(|note| note.notebook_id.as_str()).or_else(|| active.map(|note| note.notebook_id.as_str()))?;
        if listed.is_some_and(|note| note.is_deleted) || self.panda.trash {
            return Some(
                PopupMenu::new()
                    .item(item("restore", "Restore note").enabled(self.panda.connected))
                    .item(item("delete-note", "Delete permanently…").enabled(self.panda.connected && listed.is_some())),
            );
        }
        let can_change = self.panda.connected && !self.panda.instance_busy;
        let destinations = notebook_destinations(&self.panda.notebooks, notebook_id);
        let can_move = can_change && !destinations.items.is_empty();
        Some(
            PopupMenu::new()
                .item(item("edit-tags", "Edit tags").enabled(can_change))
                .item(PopupItem::submenu("Move to notebook".into(), destinations).enabled(can_move))
                .item(
                    item("pin", if listed.is_some_and(|note| note.is_pinned) { "Unpin note" } else { "Pin note" })
                        .enabled(can_change && listed.is_some()),
                )
                .item(
                    item("archive", if listed.is_some_and(|note| note.is_archived) { "Unarchive note" } else { "Archive note" })
                        .enabled(can_change && listed.is_some()),
                )
                .separator()
                .item(item("trash", "Move to trash").enabled(can_change)),
        )
    }

    fn task_context(&self, id: &str) -> Option<PopupMenu> {
        let task = self.panda.todos.iter().find(|row| row.id == id)?;
        let menu = PopupMenu::new().item(item("open", "Open task")).item(item("copy-title", "Copy task title")).separator();
        Some(if task.is_deleted || self.panda.todo_filter == "trash" {
            menu.item(item("restore", "Restore task"))
        } else {
            menu.item(item("complete", if task.status == "completed" { "Reopen task" } else { "Complete task" }))
                .item(item("trash", "Move to trash"))
        })
    }

    fn panda_context_pick(&mut self, target: &str, id: String, action: &str, tx: &mut Tx) {
        match (target, action) {
            (_, "instance") => self.panda_queue_ui("instance"),
            ("note-trash", "open-trash") => self.panda_show_trash(true),
            ("task-trash", "open-trash" | "refresh-trash") => self.panda_filter_todos("trash".into()),
            ("note-trash", "refresh-trash") if self.panda.trash => self.panda_search(self.panda.search.clone()),
            ("note-trash", "refresh-trash") => self.panda_show_trash(true),
            ("note-trash", "empty-trash") => self.panda_prepare_empty_trash(TrashKind::Notes),
            ("task-trash", "empty-trash") => self.panda_prepare_empty_trash(TrashKind::Tasks),
            ("notes", "refresh") => self.panda_refresh(),
            ("tasks", "refresh" | "open-filter") => {
                let filter = if id.is_empty() { self.panda.todo_filter.clone() } else { id };
                self.panda_filter_todos(filter);
            }
            ("notes", "open-filter") => match id.as_str() {
                "all" => self.panda_filter_notebook(None),
                "pinned" => self.panda_show_pinned(true),
                "archive" => self.panda_show_archived(true),
                "trash" => self.panda_show_trash(true),
                _ => {}
            },
            ("tasks", "new-task") => self.panda_compose_todo(),
            ("notes", "new-note") => self.panda_create_memo(),
            ("notebook", "new-note") => self.panda_create_memo_in(Some(id)),
            ("notes" | "notebook", "new-notebook") => self.panda_prompt_notebook(id, false, tx),
            ("notebook", "rename") => self.panda_prompt_notebook(id, true, tx),
            ("notebook", "open") => self.panda_filter_notebook(Some(id)),
            ("notebook", "move-up") => self.panda_move_notebook(id, -1),
            ("notebook", "move-down") => self.panda_move_notebook(id, 1),
            ("notebook", "delete-notebook") => {
                let Some(row) = self.panda.notebooks.iter().find(|row| row.id == id) else { return };
                let dialog = destructive_confirm("Delete notebook", format!("Delete “{}”?", row.name), "Delete");
                tx.confirm(dialog, move |app, answer, _| {
                    if confirmed(answer) {
                        app.panda_delete_notebook(id);
                    }
                });
            }
            ("note", "open") => self.panda_open_memo(id),
            ("note", "edit-tags") if self.panda.active.as_ref().is_some_and(|note| note.id == id) => self.panda_queue_ui("edit-tags"),
            ("note", "rename") if self.panda.active.as_ref().is_some_and(|note| note.id == id) => self.panda_prompt_note_title(tx),
            ("note", "rename") => self.panda_open_cached_memo(id, true),
            ("note", "pin") => self.panda_toggle_pin(id),
            ("note", "archive") => self.panda_toggle_archive(id),
            ("note", "restore") => self.panda_restore_memo(id),
            ("note", "trash") => self.panda_trash_memo(id),
            ("note", "delete-note") => {
                let Some(row) = self.panda.memos.iter().find(|row| row.id == id && row.is_deleted) else { return };
                if self.panda.confirm_permanent_delete {
                    let dialog = destructive_confirm(
                        "Delete note permanently",
                        format!("Delete “{}” permanently?", row.display_title()),
                        "Delete permanently",
                    );
                    tx.confirm(dialog, move |app, answer, _| {
                        if confirmed(answer) {
                            app.panda_delete_memo_permanently(id);
                        }
                    });
                } else {
                    self.panda_delete_memo_permanently(id);
                }
            }
            ("note", action) if action.starts_with("move:") => self.panda_move_memo_by_id(id, action[5..].to_owned()),
            ("task", "open") => self.panda_select_todo(id),
            ("task", "complete") => self.panda_toggle_todo(id),
            ("task", "restore") => self.panda_restore_todo(id),
            ("task", "trash") => self.panda_trash_todo(id),
            (target, "copy-title") => {
                let title = match target {
                    "notebook" => self.panda.notebooks.iter().find(|row| row.id == id).map(|row| row.name.as_str()),
                    "note" => self.panda.memos.iter().find(|row| row.id == id).map(|row| row.display_title()),
                    "task" => self.panda.todos.iter().find(|row| row.id == id).map(|row| row.title.as_str()),
                    _ => None,
                };
                if let Some(title) = title {
                    tx.copy(title.to_owned());
                }
            }
            _ => {}
        }
    }

    pub(crate) fn panda_prompt_notebook(&mut self, id: String, rename: bool, tx: &mut Tx) {
        let name = if rename {
            let Some(row) = self.panda.notebooks.iter().find(|row| row.id == id) else { return };
            row.name.clone()
        } else {
            String::new()
        };
        let dialog = Confirm::new(if rename { "Rename notebook" } else { "New notebook" }, "")
            .button("ok", if rename { "Rename" } else { "Create" }, Role::Default)
            .button("cancel", "Cancel", Role::Cancel);
        tx.prompt(dialog, name, move |app, answer, _| match answer {
            Ok(Some(name)) if rename => app.panda_rename_notebook(id, name),
            Ok(Some(name)) => app.panda_create_notebook(name, id),
            Err(error) => app.panda.status = error,
            _ => {}
        });
    }

    pub fn panda_choose_attachment(&mut self, tx: &mut Tx) {
        let Some(id) = self.panda.active.as_ref().map(|note| note.id.clone()) else { return };
        let instance = self.panda.server_url.clone();
        tx.choose_attachment(move |app, path, _| match path {
            Ok(Some(path)) if app.panda.server_url == instance && app.panda.active.as_ref().is_some_and(|note| note.id == id) => {
                app.panda_upload_attachment(path.to_string_lossy().into_owned());
            }
            Err(error) => app.panda.status = format!("Could not choose an attachment: {error}"),
            _ => {}
        });
    }
}

fn notebook_destinations(notebooks: &[NotebookRecord], current: &str) -> PopupMenu {
    let ids: HashSet<_> = notebooks.iter().map(|row| row.id.as_str()).collect();
    let mut ordered: Vec<_> = notebooks.iter().collect();
    ordered.sort_by(|a, b| (a.sort_order, &a.name, &a.id).cmp(&(b.sort_order, &b.name, &b.id)));
    let mut branches: HashMap<Option<&str>, Vec<&NotebookRecord>> = HashMap::new();
    for &row in &ordered {
        let parent = row.parent_id.as_deref().filter(|&parent| parent != row.id && ids.contains(parent));
        branches.entry(parent).or_default().push(row);
    }
    let mut visited = HashSet::new();
    let mut menu = PopupMenu::new();
    // Missing parents appear at the root. Unreachable rows from a cycle still appear once.
    for row in branches.get(&None).into_iter().flatten().copied().chain(ordered) {
        if let Some(item) = notebook_destination(row, current, &branches, &mut visited) {
            menu = menu.item(item);
        }
    }
    menu
}

fn notebook_destination<'a>(
    row: &'a NotebookRecord,
    current: &str,
    branches: &HashMap<Option<&'a str>, Vec<&'a NotebookRecord>>,
    visited: &mut HashSet<&'a str>,
) -> Option<PopupItem> {
    if !visited.insert(&row.id) {
        return None;
    }
    let destination = row.id != current;
    let children: Vec<_> = branches
        .get(&Some(row.id.as_str()))
        .into_iter()
        .flatten()
        .filter_map(|child| notebook_destination(child, current, branches, visited))
        .collect();
    let action = format!("move:{}", row.id);
    if children.is_empty() {
        return destination.then(|| PopupItem::new(&action, row.name.clone()));
    }
    let mut submenu = PopupMenu::new();
    if destination {
        submenu = submenu.item(item(&action, "Move here")).separator();
    }
    for child in children {
        submenu = submenu.item(child);
    }
    Some(PopupItem::submenu(row.name.clone(), submenu))
}

fn trash_context(connected: bool, busy: bool) -> PopupMenu {
    PopupMenu::new()
        .item(item("open-trash", "Open Trash"))
        .item(item("refresh-trash", "Refresh Trash").enabled(connected && !busy))
        .separator()
        .item(item("empty-trash", "Empty Trash…").enabled(connected && !busy))
}

#[cfg(test)]
#[path = "panda_menu_tests.rs"]
mod tests;

pub(super) fn destructive_confirm(title: &str, detail: String, label: &str) -> Confirm {
    Confirm::new(title, detail).button("cancel", "Cancel", Role::Cancel).button("ok", label, Role::Destructive)
}

pub(super) fn confirmed(answer: Result<Option<String>, String>) -> bool {
    matches!(answer, Ok(Some(id)) if id == "ok")
}
