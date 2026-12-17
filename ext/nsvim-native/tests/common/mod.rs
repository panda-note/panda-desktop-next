//! Helpers every Headless test shares: a scratch project, the app started on it on a Linux
//! desktop, and keys typed one after another.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

use nsh_core::platform::Os;
use nsh_engine::{EngineConfig, Points, Size};
use nsh_testing::Headless;

/// Config for tests: no control socket.
pub const CONFIG: &str = "[ipc]\nenabled = false\n";

/// A folder for test files, outside /tmp and outside the git checkout.
pub fn scratch() -> tempfile::TempDir {
    let base = std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&base).unwrap();
    tempfile::tempdir_in(base).unwrap()
}

/// Keeps the editor's state and config files in a scratch folder, not in the user's home.
pub fn isolate_home() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let base = std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("editor-nsh-home");
        // Setup's terminal step writes under $HOME (lines in the shell's rc file, git's global
        // config). Tests must never touch the user's own.
        let home = base.join("home");
        std::fs::create_dir_all(&home).unwrap();
        // SAFETY: set once, before any test starts the app.
        unsafe {
            #[cfg(windows)]
            if std::env::var_os("NSVIM_NEXT_HOME").is_none() {
                std::env::set_var("NSVIM_NEXT_HOME", base.join("profile"));
            }
            std::env::set_var("XDG_STATE_HOME", base.join("state"));
            std::env::set_var("XDG_CONFIG_HOME", base.join("config"));
            std::env::set_var("HOME", &home);
            std::env::set_var("SHELL", "/bin/bash");
        }
    });
}

/// The UI sets the app's runner links: NSH's base components, then the app's (`nsvim-native`).
pub fn ui_sets() -> Vec<nsh_core::element::Registry> {
    vec![nsh_base::registry(), nsvim_native::registry()]
}

/// `App.tsx` as bytecode, built once for every test in this binary.
fn bundle() -> nsh_engine::Bundle {
    static APP: std::sync::OnceLock<nsh_engine::Bundle> = std::sync::OnceLock::new();
    APP.get_or_init(|| {
        let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../App.tsx");
        nsh_testing::compile_tsx(entry, &ui_sets()).expect("App.tsx builds")
    })
    .clone()
}

/// Whether [`engine`] starts the app on macOS, not on Linux. A test binary sets it once, with
/// [`use_macos`], before it starts the app.
static MACOS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes every app this test binary starts run on macOS: `⌘` is the shortcut key.
pub fn use_macos() {
    MACOS.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// The app (`App.tsx`) on a Linux desktop, opening `pending`. The editor is a desktop app, and
/// Headless shows a window only on a desktop OS.
pub fn engine(mut pending: nsvim_native::Pending) -> Headless {
    isolate_home();
    // The key view takes the focus some frames after the window shows, and where text is typed
    // (the classic keymap) it hands the focus on to the hidden text input, whose shortcuts are
    // set only once it has the focus. A key pressed before that goes nowhere: Ctrl F, typed
    // while the input has the focus but not yet its shortcuts, opens nothing. So the app is
    // ready only when the keyboard is where the keymap puts it (`App::keyboard_settled`).
    let focused = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = focused.clone();
    let then = pending.on_session.take();
    pending.on_session = Some(Box::new(move |s: nsvim_native::Session| {
        nsh_core::prelude::spawn(async move {
            while !s.read(|a| a.keyboard_settled()) {
                nsh_core::prelude::timer(std::time::Duration::from_millis(10)).await;
            }
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        if let Some(f) = then {
            f(s);
        }
    }));
    let app = bundle();
    // One engine starts at a time, so that each takes its own launch.
    static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = STARTING.lock().unwrap_or_else(|e| e.into_inner());
    nsvim_native::launch_next(pending);
    let mut config = EngineConfig { viewport: Size::new(Points(1200.0), Points(800.0)), ui_sets: ui_sets(), ..EngineConfig::new(app) };
    config.environment.os = if MACOS.load(std::sync::atomic::Ordering::SeqCst) { Os::MacOs } else { Os::Linux };
    // The terminal editor (`nsvim` in a terminal): a terminal of 110 x 24 cells of 8 x 16 points.
    if nsvim_native::terminal() {
        config.environment.idiom = nsh_core::platform::Idiom::Terminal;
        config.viewport = Size::new(Points(880.0), Points(384.0));
    }
    let mut ui = Headless::start(config).unwrap();
    let start = std::time::Instant::now();
    while !nsvim_native::launch_taken() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "App.tsx never made its Workspace");
        ui.wait(std::time::Duration::from_millis(5)).unwrap();
    }
    while !focused.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "the key view never took the focus");
        ui.wait(std::time::Duration::from_millis(5)).unwrap();
    }
    // The shortcuts the focus set come in a batch after it: the keys are matched against the
    // screen as Headless has it, so wait until it has every batch.
    while !ui.settle() {
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "the app never settled after it took the focus");
    }
    ui
}

/// The app with `launch`.
pub fn start_with(launch: nsvim_native::Launch) -> Headless {
    engine(nsvim_native::Pending { launch, config_file: None, on_session: None })
}

/// Opens `text` as the active note's Markdown source in the editor kernel. Panda no longer reads
/// `Launch.files`, so screen tests that exercise the editor seed their fixture through this.
pub fn seed_note_session(text: String, title: String) -> Box<dyn FnOnce(Session) + Send> {
    Box::new(move |s: Session| {
        s.update(|app, _| {
            app.panda.server_url.clear();
            app.panda.connected = true;
            app.panda.active = Some(nsvim_native::app::panda::ActiveMemo {
                id: "test-note".into(),
                title: Some(title),
                markdown: text.clone(),
                ..Default::default()
            });
            app.panda.draft_markdown = text;
            app.panda.saved_text = app.panda.draft_markdown.clone();
            app.panda_bind_editor_doc();
        });
    })
}

/// The app with `files`' text open as notes, in their folder as the project, with `config` (or
/// the tests' default config).
pub fn start_files(files: &[&Path], config: Option<&str>) -> Headless {
    let seeded = files.first().and_then(|p| std::fs::read_to_string(p).ok());
    let title = files.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Note".into());
    engine(nsvim_native::Pending {
        launch: nsvim_native::Launch {
            project: files.first().and_then(|f| f.parent()).map(Path::to_path_buf),
            config: Some(config.unwrap_or(CONFIG).into()),
            files: Vec::new(),
            first_launch: false,
        },
        config_file: None,
        on_session: seeded.map(|text| seed_note_session(text, title)),
    })
}

/// The app with one file open.
pub fn start(file: &Path) -> Headless {
    start_files(&[file], None)
}

/// Writes `text` to `name` in `dir` and returns its path.
pub fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&p, text).unwrap();
    p
}

/// Presses each key in turn (`"j"`, `"shift+a"`, `"escape"`, `"ctrl+r"`).
pub fn typ(app: &mut Headless, keys: &[&str]) {
    for k in keys {
        app.press_key(k).unwrap();
    }
}

/// Types each char of `text` as a key: letters, digits, symbols and spaces.
pub fn type_text(app: &mut Headless, text: &str) {
    for c in text.chars() {
        let key = match c {
            ' ' => "space".to_string(),
            '\n' => "enter".to_string(),
            c if c.is_ascii_uppercase() => format!("shift+{}", c.to_ascii_lowercase()),
            ':' => "shift+;".into(),
            '!' => "shift+1".into(),
            '?' => "shift+/".into(),
            '_' => "shift+-".into(),
            '(' => "shift+9".into(),
            ')' => "shift+0".into(),
            '{' => "shift+[".into(),
            '}' => "shift+]".into(),
            '"' => "shift+'".into(),
            c => c.to_string(),
        };
        app.press_key(&key).unwrap();
    }
}

// Probes: the flows tests read and change the app's state on the engine thread.

use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use nsvim_native::Session;
use nsvim_native::app::App;
use nsvim_native::app::fx::Tx;

/// Work for the engine thread: a closure that gets the app's session.
pub type Job = Box<dyn FnOnce(Session) + Send>;

/// The app under test and a probe into its state.
pub struct Flow {
    pub ui: Headless,
    jobs: tokio::sync::mpsc::UnboundedSender<Job>,
}

/// The app with `launch`, probed: a task on the engine thread runs the probe's jobs with the
/// session.
pub fn flow_with(launch: nsvim_native::Launch) -> Flow {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Job>();
    let seeded = launch.files.first().and_then(|p| std::fs::read_to_string(p).ok());
    let title = launch.files.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Note".into());
    flow_with_seed(launch, seeded, title, tx, rx)
}

/// `flow_with` with an explicit note seed, so callers can avoid a duplicate local document.
fn flow_with_seed(
    launch: nsvim_native::Launch,
    seeded: Option<String>,
    title: String,
    tx: tokio::sync::mpsc::UnboundedSender<Job>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<Job>,
) -> Flow {
    let seed_fn = seeded.map(|text| seed_note_session(text, title));
    let on_session = Box::new(move |s: Session| {
        if let Some(seed) = seed_fn {
            seed(s);
        }
        spawn(async move {
            while let Some(job) = rx.recv().await {
                job(s);
            }
        });
    });
    let ui = engine(nsvim_native::Pending { launch, config_file: None, on_session: Some(on_session) });
    let f = Flow { ui, jobs: tx };
    // `engine` waited until the keyboard settled; the probe sees the same.
    assert!(f.read(|a| a.keyboard_settled()), "the keyboard moved after it settled");
    f
}

/// The app with `files` open in their folder, with `config` (or the tests' default), probed.
pub fn flow_files(files: &[&Path], config: Option<&str>) -> Flow {
    let seeded = files.first().and_then(|p| std::fs::read_to_string(p).ok());
    let title = files.first().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Note".into());
    let launch = nsvim_native::Launch {
        project: files.first().and_then(|f| f.parent()).map(Path::to_path_buf),
        config: Some(config.unwrap_or(CONFIG).into()),
        files: Vec::new(),
        first_launch: false,
    };
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Job>();
    flow_with_seed(launch, seeded, title, tx, rx)
}

/// The app with `file` open, probed. It waits until the file shows in the buffer.
pub fn flow(file: &Path, config: Option<&str>) -> Flow {
    let f = flow_files(&[file], config);
    // The file's text is seeded into the active note's editor doc.
    assert!(f.read(|a| !a.ed.docs.is_empty()), "the note's source document is open");
    f
}

/// Config for the flows: no socket, and the keymap `map`.
pub fn keymap_config(map: &str) -> String {
    format!("{CONFIG}[keys]\nmap = \"{map}\"\n")
}

impl Flow {
    /// Runs `job` on the engine thread and waits for its answer.
    pub fn on_engine<R: Send + 'static>(&self, job: impl FnOnce(Session) -> R + Send + 'static) -> R {
        let (tx, rx) = std::sync::mpsc::channel();
        let job: Job = Box::new(move |s| {
            let _ = tx.send(job(s));
        });
        self.jobs.send(job).map_err(|_| "the probe task ended").unwrap();
        rx.recv_timeout(Duration::from_secs(20)).expect("the engine ran the probe")
    }

    /// Reads the app's state.
    pub fn read<R: Send + 'static>(&self, f: impl FnOnce(&App) -> R + Send + 'static) -> R {
        self.on_engine(move |s| s.read(f))
    }

    /// Changes the app's state through `Session::update`, as an input handler does.
    pub fn update<R: Send + 'static>(&mut self, f: impl FnOnce(&mut App, &mut Tx) -> R + Send + 'static) -> R {
        let r = self.on_engine(move |s| s.update(f));
        self.ui.catch_up();
        r
    }

    /// Whether `cond` holds now.
    pub fn check(&self, cond: impl Fn(&App) -> bool + Send + 'static) -> bool {
        self.read(cond)
    }

    /// Waits until `cond` holds, with the real workers running. Panics with `what` after 20 s.
    pub fn settle(&mut self, what: &str, cond: impl Fn(&App) -> bool + Send + Sync + Clone + 'static) {
        let start = Instant::now();
        loop {
            let c = cond.clone();
            if self.read(c) {
                self.ui.catch_up();
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{what}: nothing happened in 20 s");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Waits until the active buffer is `path`.
    pub fn wait_open(&mut self, path: &Path) {
        let p = path.to_path_buf();
        self.settle("the file opens", move |a| a.ed.has_doc() && a.ed.buf().path.as_deref() == Some(p.as_path()));
    }

    /// Presses the key for each char of `text`, as `key_name` names it.
    pub fn keys(&mut self, text: &str) {
        for c in text.chars() {
            self.ui.press_key(&key_name(c)).unwrap();
        }
    }

    /// Presses one keystroke, as `nsh/keymap` names it (`"ctrl+d"`, `"shift+tab"`).
    pub fn press(&mut self, stroke: &str) {
        self.ui.press_key(stroke).unwrap();
    }

    /// The active buffer's text.
    pub fn text(&self) -> String {
        self.read(|a| a.ed.buf().text())
    }

    /// The message on the command line, if any.
    pub fn msg(&self) -> Option<(String, bool)> {
        self.read(|a| a.ed.msg.as_ref().map(|m| (m.text.clone(), m.error)))
    }

    /// Whether the message on the command line holds `part`.
    pub fn said(&self, part: &str) -> bool {
        self.msg().is_some_and(|(m, _)| m.contains(part))
    }

    /// Sends the agent request `cmd` with `args`, as the socket does, and returns the answer.
    pub fn ask(&mut self, cmd: &str, args: serde_json::Value) -> nsvim_native::ipc::Response {
        let (tx, rx) = std::sync::mpsc::channel();
        let req = nsvim_native::ipc::Request { id: 7, cmd: cmd.into(), args };
        self.update(move |a, t| a.ipc(req, tx, t));
        rx.recv_timeout(Duration::from_secs(5)).expect("an answer")
    }
}

/// The keystroke that types `c` on a US layout: `"shift+a"` for `A`, `"shift+;"` for `:`,
/// `"enter"` for a line break and `"escape"` for `\x1b`.
pub fn key_name(c: char) -> String {
    const SHIFTED: &[(char, char)] = &[
        ('~', '`'),
        ('!', '1'),
        ('@', '2'),
        ('#', '3'),
        ('$', '4'),
        ('%', '5'),
        ('^', '6'),
        ('&', '7'),
        ('*', '8'),
        ('(', '9'),
        (')', '0'),
        ('_', '-'),
        ('+', '='),
        ('{', '['),
        ('}', ']'),
        ('|', '\\'),
        (':', ';'),
        ('"', '\''),
        ('<', ','),
        ('>', '.'),
        ('?', '/'),
    ];
    match c {
        ' ' => "space".into(),
        '\n' => "enter".into(),
        '\x1b' => "escape".into(),
        '\t' => "tab".into(),
        c if c.is_ascii_uppercase() => format!("shift+{}", c.to_ascii_lowercase()),
        c => match SHIFTED.iter().find(|(s, _)| *s == c) {
            Some((_, base)) => format!("shift+{base}"),
            None => c.to_string(),
        },
    }
}

/// The Rust file most flows edit.
pub const SRC: &str = "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"{}\", a + b);\n}\n";

/// The app with `main.rs` holding `src` open, in keymap `map`. Keep the folder alive while the
/// test runs.
pub fn rust_flow(map: &str, src: &str) -> (tempfile::TempDir, Flow) {
    let dir = scratch();
    let file = write(dir.path(), "main.rs", src);
    let f = flow(&file, Some(&keymap_config(map)));
    (dir, f)
}

/// A point in a view, in points from its top left.
pub fn point(x: f32, y: f32) -> nsh_core::geometry::Point<Points> {
    nsh_core::geometry::Point { x: Points(x), y: Points(y) }
}

impl Flow {
    /// A middle-button click on the view `selector` names: its release, at `at` in the view, as
    /// the desktop hosts report it. Headless has no step for the middle button.
    pub fn middle_click(&mut self, selector: &str, at: nsh_core::geometry::Point<Points>) {
        use nsh_core::{EventKind, EventPayload, MouseButton, MouseEvent};
        let id = self.ui.screen().id(selector).unwrap();
        let event = MouseEvent::released(at, at, Default::default(), MouseButton::Middle);
        self.ui.engine().control().dispatch_event(id, EventKind::MouseUp, EventPayload::Mouse(event));
        self.ui.wait(Duration::from_millis(50)).unwrap();
    }
}
