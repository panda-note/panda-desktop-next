//! Opening another project: `Open project` (`SPC o`, Ctrl/⌘ O, `:Projects`, the palette)
//! lists the recent projects and a folder dialog. The pick opens in a window of its own, as
//! `nvim <folder>` does, so an editor already running for that project takes it. A window
//! with no file open gives its place to the new one.

use std::path::{Path, PathBuf};

use super::App;
use super::fx::Tx;

/// A project's folder as the list shows it: under the home folder as `~/…`.
pub fn shown(root: &Path) -> String {
    shown_from(root, dirs::home_dir().as_deref())
}

fn shown_from(root: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| root.strip_prefix(h).ok()) {
        Some(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => root.display().to_string(),
    }
}

/// Files the system opens the app with at launch come within this time of the start.
const LAUNCH_FILES_SECS: f64 = 3.0;

impl App {
    /// Opens `root` as a project in a window of its own. This window closes when it has no
    /// file open, so opening a project right after start feels like opening it here.
    pub fn open_project(&mut self, root: PathBuf, tx: &mut Tx) {
        if root == self.ed.root {
            return;
        }
        if !root.is_dir() {
            return self.ed.error(format!("not a folder: {}", root.display()));
        }
        tx.open_project(root);
        if !self.ed.has_doc() {
            self.quit(tx);
        }
    }

    /// Opens the files the system opens the app with: Open With, a double click in the file
    /// manager, a drop on the app's icon. A file of this project opens here. Another path opens
    /// as `nvim <path>` does: in the editor running for its project, else in a window of its
    /// own. This window then closes when it has no file open, or when it only restored the last
    /// project for a launch that the files started.
    pub fn open_files(&mut self, paths: Vec<PathBuf>, tx: &mut Tx) {
        let here = self.welcome.is_none();
        let (mut opened, mut handed) = (false, false);
        for path in paths {
            if here && path.is_file() && path.starts_with(&self.ed.root) {
                self.overlay = super::Overlay::None;
                self.open_path(path, None);
                opened = true;
            } else if path != self.ed.root {
                tx.open_project(path);
                handed = true;
            }
        }
        if opened {
            // The file comes after the session's files, and it is the one to show.
            self.restore_active = None;
            self.raise = Some(None);
        }
        let for_files = self.bare_start && self.clock < LAUNCH_FILES_SECS;
        if handed && !opened && (!self.ed.has_doc() || for_files) {
            self.quit(tx);
        }
    }

    /// Shows the system's folder dialog, then opens the folder picked.
    pub fn choose_folder(&mut self, tx: &mut Tx) {
        let start = self.ed.root.parent().map(Path::to_path_buf).unwrap_or_else(|| self.ed.root.clone());
        tx.choose_folder(start, |a, picked, tx| match picked {
            Ok(Some(root)) => a.open_project(root, tx),
            Ok(None) => {}
            // A terminal has no folder dialog: type the folder on the command line.
            Err(_) => {
                let start = super::tilde(&a.ed.root.parent().map(Path::to_path_buf).unwrap_or_else(|| a.ed.root.clone()));
                editor::vim::open_cmdline(&mut a.ed, ':', &format!("Open {}/", start.trim_end_matches('/')));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_under_home_show_with_a_tilde() {
        let home = Path::new("/home/dev");
        assert_eq!(shown_from(Path::new("/home/dev/work/nsh"), Some(home)), "~/work/nsh");
        assert_eq!(shown_from(Path::new("/srv/app"), Some(home)), "/srv/app");
        assert_eq!(shown_from(home, Some(home)), "/home/dev");
    }
}

#[cfg(test)]
mod flow_tests {
    use std::path::PathBuf;

    use editor::editor::{KeyCode, KeyInput};

    use crate::app::fx::{Effect, Tx};
    use crate::app::{App, Overlay, PickKind};

    fn app(root: PathBuf) -> App {
        let cfg = toml::from_str("[ipc]\nenabled = false\n").unwrap();
        App::new(cfg, root, false, None)
    }

    #[test]
    #[ignore = "Panda Note removed SPC o (Open project / folder picker) from the leader menu; see docs/PRODUCT.md"]
    fn the_leader_o_lists_the_folder_dialog_first() {
        let mut a = app(PathBuf::from("/project"));
        let mut tx = Tx::new();
        a.key(KeyInput::ch(' '), &mut tx);
        a.key(KeyInput::ch('o'), &mut tx);
        let Overlay::Pick(p) = &a.overlay else { panic!("no picker") };
        assert_eq!(p.kind, PickKind::Projects);
        assert_eq!(p.items[0], "Open folder…");
        a.key(KeyInput::plain(KeyCode::Enter), &mut tx);
        assert!(matches!(a.overlay, Overlay::None));
        assert!(tx.effects.iter().any(|e| matches!(e, Effect::ChooseFolder(..))));
    }

    #[test]
    fn a_window_with_no_file_open_gives_its_place_to_the_project() {
        let other = tempfile::tempdir().unwrap();
        let mut a = app(PathBuf::from("/project"));
        let mut tx = Tx::new();
        a.open_project(other.path().to_path_buf(), &mut tx);
        assert!(matches!(tx.effects.first(), Some(Effect::OpenProject(p)) if p == other.path()));
        assert!(tx.effects.iter().any(|e| matches!(e, Effect::Quit)));
    }

    #[test]
    fn the_same_project_or_a_missing_folder_opens_nothing() {
        let mut a = app(PathBuf::from("/project"));
        let mut tx = Tx::new();
        a.open_project(PathBuf::from("/project"), &mut tx);
        a.open_project(PathBuf::from("/no/such/folder"), &mut tx);
        assert!(tx.effects.is_empty());
    }

    fn with_doc(a: &mut App) {
        use editor::buffer::Buffer;
        use editor::editor::Doc;
        a.ed.docs.push(Doc::new(Buffer::from_str("one\n")));
    }

    #[test]
    fn a_file_of_this_project_opens_here() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.md");
        std::fs::write(&file, "# Notes\n").unwrap();
        let mut a = app(dir.path().to_path_buf());
        let mut tx = Tx::new();
        a.open_files(vec![file], &mut tx);
        assert!(tx.effects.is_empty());
        assert!(a.raise.is_some());
    }

    #[test]
    fn a_file_of_another_project_opens_as_nvim_file_does() {
        let other = tempfile::tempdir().unwrap();
        let file = other.path().join("lib.rs");
        std::fs::write(&file, "fn b() {}\n").unwrap();
        let mut a = app(PathBuf::from("/project"));
        with_doc(&mut a);
        a.clock = 1.0;
        let mut tx = Tx::new();
        a.open_files(vec![file.clone()], &mut tx);
        assert!(matches!(tx.effects.as_slice(), [Effect::OpenProject(p)] if *p == file));
    }

    #[test]
    fn a_window_the_launch_restored_gives_its_place_to_the_files() {
        let other = tempfile::tempdir().unwrap();
        let file = other.path().join("lib.rs");
        std::fs::write(&file, "fn b() {}\n").unwrap();
        let mut a = app(PathBuf::from("/project"));
        with_doc(&mut a);
        a.bare_start = true;
        a.clock = 1.0;
        let mut tx = Tx::new();
        a.open_files(vec![file.clone()], &mut tx);
        assert!(tx.effects.iter().any(|e| matches!(e, Effect::Quit)));
        // Later, the user works in the window: it stays.
        a.exited = false;
        a.clock = 60.0;
        let mut tx = Tx::new();
        a.open_files(vec![file], &mut tx);
        assert!(!tx.effects.iter().any(|e| matches!(e, Effect::Quit)));
    }

    #[test]
    fn the_welcome_window_hands_the_file_on_and_closes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("readme.txt");
        std::fs::write(&file, "text\n").unwrap();
        let mut a = app(dir.path().to_path_buf());
        a.start_welcome_with(Vec::new());
        let mut tx = Tx::new();
        a.open_files(vec![file.clone()], &mut tx);
        assert!(matches!(tx.effects.first(), Some(Effect::OpenProject(p)) if *p == file));
        assert!(tx.effects.iter().any(|e| matches!(e, Effect::Quit)));
    }
}
