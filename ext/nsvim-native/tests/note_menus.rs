mod common;

use std::time::Duration;

use nsvim_native::app::panda::ActiveMemo;
use nsvim_native::{Launch, Pending};

fn note_workspace() -> (nsh_testing::Headless, tempfile::TempDir) {
    let dir = common::scratch();
    let ui = common::engine(Pending {
        launch: Launch { project: Some(dir.path().into()), config: Some(common::CONFIG.into()), files: Vec::new(), first_launch: false },
        config_file: None,
        on_session: Some(Box::new(|session| {
            session.update(|app, _| {
                app.panda.server_url.clear();
                app.panda.connected = true;
                app.panda.active = Some(ActiveMemo { id: "example".into(), title: Some("Example".into()), ..Default::default() });
                app.panda.draft_markdown = "alpha".into();
                app.panda.saved_text = "alpha".into();
                app.panda_bind_editor_doc();
            });
        })),
    });
    (ui, dir)
}

#[test]
fn the_note_toolbar_uses_icons_and_opens_the_same_actions() -> Result<(), String> {
    let (mut ui, _dir) = note_workspace();
    ui.wait_for("id:text-area")?;
    ui.wait_for("label:Preview")?;
    ui.wait_for("label:More")?;
    assert!(!ui.screen().matches("text:Preview")?);
    assert!(!ui.screen().matches("text:More")?);
    ui.press("id:panda-preview-toggle")?;
    ui.wait_for("id:panda-note-preview")?;
    ui.wait_for("label:Edit")?;
    ui.press("id:panda-preview-toggle")?;
    ui.wait_for("id:text-area")?;
    ui.press("id:panda-note-actions")?;
    ui.wait_for("role:menuitem[Edit tags]")?;
    ui.press_key("escape")?;
    ui.wait_for_gone("role:menuitem[Edit tags]", Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn note_editing_and_preview_share_the_workspace_menu() -> Result<(), String> {
    let (mut ui, _dir) = note_workspace();
    ui.wait_for("id:text-area")?;
    ui.right_click("id:text-area")?;
    ui.wait_for("role:menuitem[Paste]")?;
    ui.wait_for("role:menuitem[Preview note]")?;
    ui.press("role:menuitem[Preview note]")?;
    ui.wait_for("id:panda-note-preview")?;
    ui.right_click("id:panda-note-preview")?;
    ui.wait_for("role:menuitem[Copy]")?;
    ui.press("role:menuitem[Edit note]")?;
    ui.wait_for_gone("id:panda-note-preview", Duration::from_secs(2))?;
    ui.wait_for("id:text-area")?;

    if cfg!(windows) {
        ui.press_keys(&["0", "v", "e", "ctrl+c"])?;
        ui.wait_until("selection copied to the system clipboard", Duration::from_secs(2), |s| s.clipboard() == Some("alpha"))?;
        ui.set_clipboard(Some("beta".into()));
        ui.press_key("ctrl+v")?;
        ui.wait_for("text:beta")?;
        ui.press_key("ctrl+z")?;
        ui.wait_for("text:alpha")?;
        ui.press_key("i")?;
        common::type_text(&mut ui, "new");
        ui.press_key("ctrl+z")?;
        ui.wait_for("text:alpha")?;
        ui.wait_for("text:INSERT")?;
    }
    Ok(())
}
