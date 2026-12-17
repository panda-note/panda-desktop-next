mod common;

use std::time::Duration;

use nsvim_native::app::panda::TodoRecord;
use nsvim_native::{Launch, Pending};

/// `SPC t` opens the task popup instead of putting the caret in the inline "Add a task" field.
/// The popup filters the tasks that are loaded, opens the selected one, and offers a create row.
#[test]
fn spc_t_opens_the_task_search_popup() -> Result<(), String> {
    let dir = common::scratch();
    let mut ui = common::engine(Pending {
        launch: Launch {
            project: Some(dir.path().to_path_buf()),
            config: Some(common::CONFIG.into()),
            files: Vec::new(),
            first_launch: false,
        },
        config_file: None,
        on_session: Some(Box::new(|session| {
            session.update(|app, _| {
                app.panda.server_url.clear();
                app.panda.connected = true;
                app.panda.todos = vec![
                    TodoRecord { id: "first".into(), title: "First task".into(), note: "first".into(), status: "open".into(), ..Default::default() },
                    TodoRecord { id: "second".into(), title: "Second task".into(), note: "second".into(), status: "open".into(), ..Default::default() },
                ];
            });
        })),
    });

    ui.press_keys(&["space", "t"])?;
    ui.wait_for("id:panda-todo-search-popup")?;
    ui.wait_for("id:panda-todo-search-input")?;
    ui.type_text("id:panda-todo-search-input", "second")?;
    ui.wait_for("text:Second task")?;
    ui.press_key("escape")?;
    ui.wait_for_gone("id:panda-todo-search-popup", Duration::from_secs(3))?;

    // A query with no match still offers to create a task with that title.
    ui.press_keys(&["space", "t"])?;
    ui.wait_for("id:panda-todo-search-input")?;
    ui.type_text("id:panda-todo-search-input", "new task")?;
    ui.wait_for("text:/Create task/")?;
    Ok(())
}
