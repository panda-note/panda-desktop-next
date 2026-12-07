//! The lifecycle without a window: config reloads, the Omarchy theme, closing over unsaved
//! edits, and the window's attributes from the config.

use std::path::PathBuf;

use editor::buffer::Buffer;
use editor::editor::{Doc, Keymap};

use super::App;
use super::fx::{Effect, Tx};
use crate::config::Config;
use crate::services::Event;
use crate::theme::{Omarchy, Palette};

fn app() -> App {
    App::new(Config::default(), PathBuf::from("/p"), false, None)
}

fn quits(tx: &Tx) -> bool {
    tx.effects.iter().any(|e| matches!(e, Effect::Quit))
}

fn message(app: &App) -> String {
    app.ed.msg.as_ref().map(|m| m.text.clone()).unwrap_or_default()
}

#[test]
fn a_changed_config_applies_and_the_editors_own_write_does_nothing() {
    let mut a = app();
    let mut cfg = Config::default();
    cfg.keys.map = "classic".into();
    a.event(Event::Config(Ok(cfg.clone())), &mut Tx::new());
    assert_eq!(a.ed.keymap, Keymap::Classic);
    assert_eq!(a.disk_cfg, cfg);
    assert!(message(&a).contains("config.toml changed on disk"), "{}", message(&a));
    a.ed.message("other");
    a.event(Event::Config(Ok(cfg)), &mut Tx::new());
    assert_eq!(message(&a), "other", "the same config again changes nothing");
}

#[test]
fn a_config_save_that_finishes_after_settings_closes_leaves_the_status_alone() {
    let mut a = app();
    a.open_settings();
    a.close_settings();
    a.ed.message("Note saved");
    let mut tx = Tx::new();
    a.config_written(Ok(()), &mut tx);
    assert_eq!(message(&a), "Note saved");
    a.config_written(Err("Could not save settings".into()), &mut tx);
    assert_eq!(message(&a), "Could not save settings");
}

#[test]
fn settings_and_zoom_do_not_echo_configuration_values_in_the_status() {
    let mut a = app();
    a.ed.message("Note saved");
    a.open_settings();
    a.settings_step("ui.size", 1.0);
    assert_eq!(a.cfg.ui.size, a.disk_cfg.ui.size);
    a.close_settings();
    a.zoom(super::view_cmds::Zoom::In);
    assert_eq!(message(&a), "Note saved");
}

#[test]
fn a_config_that_does_not_parse_keeps_the_one_in_use() {
    let mut a = app();
    a.event(Event::Config(Err("config.toml: expected `]`".into())), &mut Tx::new());
    assert_eq!(a.cfg, Config::default());
    assert!(message(&a).contains("expected"));
}

#[test]
fn a_new_omarchy_theme_recolours_the_editor() {
    let mut a = app();
    a.cfg.theme.mode = "omarchy".into();
    let before: Palette = crate::ui::palette(&a, true);
    let mut palette = crate::theme::builtin("light");
    palette.bg = crate::color::hex("#123456").unwrap();
    let o = Omarchy { name: "test".into(), palette, dir: PathBuf::from("/themes/test") };
    a.event(Event::Omarchy(Some(o)), &mut Tx::new());
    let after = crate::ui::palette(&a, true);
    assert_ne!(before.bg, after.bg);
    assert_eq!(after.bg.to_hex(), "#123456");
}

#[test]
fn closing_over_unsaved_edits_asks_in_a_dialog() {
    let mut a = app();
    let mut doc = Doc::new(Buffer::from_str("x\n"));
    doc.buf.begin(Default::default());
    let at = doc.buf.len_chars();
    doc.buf.replace(at, at, "y");
    doc.buf.commit(Default::default());
    a.ed.docs.push(doc);
    // A unit test writes no session file into the user's state folder.
    a.exited = true;
    let mut tx = Tx::new();
    a.close_requested(&mut tx);
    assert!(!quits(&tx));
    let dialogs = |tx: &Tx| tx.effects.iter().filter(|e| matches!(e, Effect::Confirm(..))).count();
    assert_eq!(dialogs(&tx), 1);
    a.close_requested(&mut tx);
    assert_eq!(dialogs(&tx), 1, "a second close while the dialog shows asks no second time");
    let i = tx.effects.iter().position(|e| matches!(e, Effect::Confirm(..))).unwrap();
    let Effect::Confirm(dialog, then) = tx.effects.remove(i) else { unreachable!() };
    assert!(dialog.title.starts_with("Save changes to"), "{}", dialog.title);
    let mut tx = Tx::new();
    then(&mut a, Ok(Some(super::unsaved::CANCEL.into())), &mut tx);
    assert!(!quits(&tx), "cancel keeps the window");
    let mut tx = Tx::new();
    a.close_requested(&mut tx);
    let i = tx.effects.iter().position(|e| matches!(e, Effect::Confirm(..))).expect("it asks again after a cancel");
    let Effect::Confirm(_, then) = tx.effects.remove(i) else { unreachable!() };
    then(&mut a, Ok(Some(super::unsaved::DISCARD.into())), &mut tx);
    assert!(quits(&tx), "don't save quits");
}

#[test]
fn the_window_follows_the_config() {
    let mut cfg = Config::default();
    let a = crate::window_attributes(&cfg);
    assert_eq!(a.transparent, Some(false));
    assert_eq!(a.close_on_press, Some(false), "the app decides about unsaved edits");
    let min = a.min_size.flatten().expect("a least size");
    assert_eq!((min.width.0, min.height.0), crate::MIN_SIZE);
    let bar = a.title_bar.expect("a title bar");
    assert_eq!(bar.style, nsh_core::desktop::TitleBarStyle::Hidden, "the app draws the title bar");
    assert_eq!(bar.height, Some(nsh_core::geometry::Points(crate::TITLE_BAR)));
    cfg.window.opacity = 90;
    assert_eq!(crate::window_attributes(&cfg).transparent, Some(true));
    assert_eq!(crate::opacity(&cfg), 0.9);
    cfg.window.opacity = 10;
    assert_eq!(crate::opacity(&cfg), 0.7, "never less than 70%");
}

#[test]
fn setup_takes_the_workers_answers() {
    use crate::services::probe::Answer;
    let mut a = App::new(Config::default(), PathBuf::from("/p"), true, None);
    a.setup_answer(Answer::Facts { exe: Some(PathBuf::from("/opt/editor")), dev_build: false, nvim_leader: Some('\\') });
    let super::Screen::Setup(s) = &a.screen else { panic!("setup shows") };
    assert_eq!((s.exe.clone(), s.nvim_leader), (Some(PathBuf::from("/opt/editor")), Some('\\')));
}

/// A development build must not put its own path in the shell, git or the desktop.
#[test]
fn a_development_build_skips_the_terminal_step_and_runs_nothing() {
    use crate::services::probe::Answer;
    let mut a = App::new(Config::default(), PathBuf::from("/p"), true, None);
    if let super::Screen::Setup(s) = &mut a.screen {
        s.terminal = true;
        s.step = 4;
        for key in ["vim", "env", "git", "default"] {
            s.flip(key);
        }
    }
    let exe = PathBuf::from("/home/dev/nsvim/.nsh/rust/target/debug/nsh-app-nsvim-native-linux-host");
    a.setup_answer(Answer::Facts { exe: Some(exe), dev_build: true, nvim_leader: None });
    let super::Screen::Setup(s) = &a.screen else { panic!("setup shows") };
    assert!(s.dev_build);
    assert_eq!(s.step, 5, "the terminal step was open, so ready shows");
    assert_eq!(s.steps(), ["Keys", "Mouse", "Look", "Ready"]);
    assert!(s.commands().is_empty(), "{:?}", s.commands());
    let cli = &s.cfg.cli;
    assert!(!cli.vim_aliases && !cli.editor_env && !cli.git && !cli.default_app, "every integration is off");
    a.setup_go(-1);
    a.setup_go(1);
    let super::Screen::Setup(s) = &a.screen else { panic!("setup shows") };
    assert_eq!(s.step, 5, "back and on go over the terminal step");
}
