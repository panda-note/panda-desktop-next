//! Verify that the production entry builds and mounts the notes workspace.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{isolate_home, ui_sets, CONFIG};
use nsh_core::platform::Os;
use nsh_engine::{EngineConfig, Points, Size};
use nsh_testing::Headless;

fn smoke_panda_bundle() -> nsh_engine::Bundle {
    let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../App.tsx");
    nsh_testing::compile_tsx(entry, &ui_sets()).expect("App.tsx builds")
}

#[test]
fn smoke_panda_tsx_compiles() {
    let _ = smoke_panda_bundle();
}

#[test]
fn smoke_panda_shows_connect_chrome() -> Result<(), String> {
    isolate_home();
    let app = smoke_panda_bundle();
    let dir = common::scratch();
    nsvim_native::launch_next(nsvim_native::Pending {
        launch: nsvim_native::Launch {
            project: Some(dir.path().to_path_buf()),
            config: Some(CONFIG.into()),
            files: Vec::new(),
            first_launch: false,
        },
        config_file: None,
        on_session: None,
    });
    let mut config = EngineConfig {
        viewport: Size::new(Points(1200.0), Points(800.0)),
        ui_sets: ui_sets(),
        ..EngineConfig::new(app)
    };
    // Match other Headless app tests: desktop host, Linux OS tag.
    config.environment.os = Os::Linux;
    let mut ui = Headless::start(config).map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    while !nsvim_native::launch_taken() {
        if start.elapsed() > Duration::from_secs(15) {
            return Err("The app never mounted its Workspace".into());
        }
        ui.wait(Duration::from_millis(10)).map_err(|e| e.to_string())?;
    }
    ui.wait_for("text:Panda Note").map_err(|e| e.to_string())?;
    ui.wait_for("id:panda-status-bar >> id:panda-workspace-status").map_err(|e| e.to_string())?;
    let screen = ui.screen();
    assert!(screen.matches("id:panda-status-bar >> text:Connect to your Panda Server")?);
    assert!(!screen.matches("id:panda-title-bar >> text:Connect to your Panda Server")?);
    let status = screen.layout("id:panda-status-bar")?.ok_or("No workspace status bar")?.bounds;
    let title = screen.layout("id:panda-title-bar")?.ok_or("No title bar")?.bounds;
    assert_eq!(status.origin.x, title.origin.x);
    assert_eq!(status.size.width, title.size.width);
    assert!((status.origin.y.0 + status.size.height.0 - 800.0).abs() < 1.0);
    Ok(())
}
