mod common;

use nsvim_native::app::panda::TodoRecord;
use nsvim_native::{Launch, Pending};

#[test]
fn task_notes_use_vim_and_keep_each_tasks_draft() -> Result<(), String> {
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
    ui.press("text:Todos")?;
    ui.wait_for("id:panda-task-editor")?;
    ui.type_text("id:panda-task-search", "task")?;
    ui.press_keys(&["tab", "enter"])?;
    ui.wait_for("text:second").map_err(|error| format!("Tab: {error}"))?;
    ui.type_text("id:panda-task-search", "")?;
    ui.press_keys(&["shift+tab", "enter"])?;
    ui.wait_for("text:first").map_err(|error| format!("Shift+Tab: {error}"))?;
    ui.type_text("id:panda-task-search", "")?;
    ui.press_keys(&["down", "enter"])?;
    ui.wait_for("text:second").map_err(|error| format!("Down: {error}"))?;
    ui.type_text("id:panda-task-search", "")?;
    ui.press_keys(&["up", "enter"])?;
    ui.wait_for("text:first").map_err(|error| format!("Up: {error}"))?;
    ui.press_key("i")?;
    ui.wait_for("text:INSERT")?;
    common::type_text(&mut ui, "draft");
    ui.press_key("escape")?;
    ui.wait_for("text:Unsaved changes")?;
    ui.press("id:task-second")?;
    ui.wait_for_gone("text:Unsaved changes", std::time::Duration::from_secs(2))?;
    ui.press("id:task-first")?;
    ui.wait_for("text:Unsaved changes")?;
    ui.press_keys(&["shift+;", "w", "enter"])?;
    ui.wait_for("text:/Connect to Panda Server first/")?;
    Ok(())
}
