use super::*;

#[test]
fn trash_shows_only_trash_actions_and_disables_empty_when_unavailable() {
    let menu = trash_context(true, false);
    assert_eq!(menu.items.iter().flatten().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        ["open-trash", "refresh-trash", "empty-trash"]);
    for (connected, busy) in [(false, false), (true, true)] {
        let menu = trash_context(connected, busy);
        assert!(menu.items.iter().flatten().find(|row| row.id == "open-trash").unwrap().enabled);
        assert!(!menu.items.iter().flatten().find(|row| row.id == "empty-trash").unwrap().enabled);
    }
}

#[test]
fn more_uses_the_native_note_actions_without_attachment_controls() {
    let mut app = App::new(crate::config::Config::default(), std::path::PathBuf::from("/p"), false, None);
    app.panda.active = Some(super::super::panda::ActiveMemo { id: "note-a".into(), ..Default::default() });
    let menu = app.note_more_context("note-a").unwrap();
    let labels: Vec<_> = menu.items.iter().flatten().map(|row| row.title.as_str()).collect();
    assert_eq!(labels, ["Edit tags", "Move to notebook", "Pin note", "Archive note", "Move to trash"]);
    app.panda.trash = true;
    let menu = app.note_more_context("note-a").unwrap();
    assert_eq!(menu.items.iter().flatten().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["restore", "delete-note"]);
}

#[test]
fn both_move_menus_keep_the_current_notebooks_children_and_offer_parent_destinations() {
    use super::super::panda::{ActiveMemo, MemoRecord};
    let mut app = App::new(crate::config::Config::default(), std::path::PathBuf::from("/p"), false, None);
    app.panda.connected = true;
    app.panda.active = Some(ActiveMemo { id: "note".into(), notebook_id: "work".into(), ..Default::default() });
    app.panda.memos.push(MemoRecord { id: "note".into(), notebook_id: "work".into(), ..Default::default() });
    let notebook = |id: &str, name: &str, parent: Option<&str>, order| NotebookRecord {
        id: id.into(),
        name: name.into(),
        parent_id: parent.map(str::to_owned),
        sort_order: order,
        ..Default::default()
    };
    app.panda.notebooks = vec![
        notebook("journal", "Journal", Some("personal"), 0),
        notebook("work", "Work", None, 1),
        notebook("projects", "Projects", Some("work"), 0),
        notebook("personal", "Personal", None, 2),
    ];
    for menu in [app.note_context("note").unwrap(), app.note_more_context("note").unwrap()] {
        let move_menu = menu.items.iter().flatten().find(|item| item.title == "Move to notebook").unwrap();
        assert!(move_menu.enabled);
        let roots: Vec<_> = move_menu.children.as_ref().unwrap().items.iter().flatten().collect();
        assert_eq!(roots.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(), ["Work", "Personal"]);
        let work = roots[0].children.as_ref().unwrap();
        assert_eq!(work.items.iter().flatten().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["move:projects"]);
        let personal = roots[1].children.as_ref().unwrap();
        assert_eq!(personal.items.iter().flatten().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["move:personal", "move:journal"]);
    }
}
