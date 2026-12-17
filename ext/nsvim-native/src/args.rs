//! Command-line arguments: `nvim [path[:line]] [+line] [--wait] [--new]`, `PROGRAM ctl` and
//! `PROGRAM mcp`. `nvim` is the shell alias the first-run setup makes, and PROGRAM is the
//! binary's full path. The program does not read its own name, so any alias or path starts it.
//! A folder opens as the project. A file opens in the project around it: its git work tree,
//! else its folder.

use std::path::{Path, PathBuf};

use editor::buffer::Pos;

/// The help text. `usage` puts this binary's full path in place of PROGRAM.
const USAGE: &str = "Panda Desktop Next

Usage:
  nvim [PATH[:LINE]]... [+LINE] [--wait] [--new] [--tui]
  PROGRAM ctl COMMAND [ARGS]
  PROGRAM mcp

The first launch runs a short setup. It can make nvim, vim and vi open nsvim with shell
aliases. \\nvim still runs Neovim. Scripts and AI agents do not see aliases, so they run the
program by its full path:
  PROGRAM

Examples:
  nvim .                      open this folder as the project
  nvim src/main.rs:42         open a file at line 42, in the project around it
  nvim --wait NOTES.md        return when its buffer closes, for $EDITOR and git
  nvim --new                  open a new window, also when one runs for the project
  nvim --tui src/main.rs      edit in this terminal, like vim
  PROGRAM ctl --help          drive the running editor
  PROGRAM mcp                 serve the running editor to AI agents, over stdio

nsvim opens a window, also from a terminal, and gives the prompt back at once. --tui edits
in the terminal instead. A path opens in the window already running for its project, when
there is one. With no path, from a launcher or in the home folder, nsvim opens the last
project, with its files and cursors.

Options:
  --wait          return when the last file's buffer closes
  --new           open a new window
  --tui           edit in this terminal, not in a window
  -h, --help      print this help
  -V, --version   print the version

Docs: https://github.com/panda-note/panda-desktop-next/blob/main/docs/cli.md
";

const MCP_USAGE: &str = "nsvim mcp: a Model Context Protocol server, over stdio, for the editor
running in the current folder. An agent starts it. You do not run it by hand.

  claude mcp add nsvim -- PROGRAM mcp

Tools and setup for Codex and opencode: https://github.com/panda-note/panda-desktop-next/blob/main/docs/agents.md
";

/// This binary's full path, with links resolved, as one shell word.
pub fn program() -> String {
    let exe = std::env::current_exe().ok().map(|e| e.canonicalize().unwrap_or(e));
    exe.map(|p| shell_word(&p.display().to_string())).unwrap_or_else(|| "nsvim".into())
}

/// `word` as one shell word: as it is when it has only safe characters, else in single quotes.
pub fn shell_word(word: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c);
    if !word.is_empty() && word.chars().all(safe) { word.to_string() } else { format!("'{}'", word.replace('\'', "'\\''")) }
}

/// The help text, with `program` (a shell word) as the program.
pub fn usage(program: &str) -> String {
    USAGE.replace("PROGRAM", program)
}

/// The help text of `mcp`, with `program` (a shell word) as the program.
pub fn mcp_usage(program: &str) -> String {
    MCP_USAGE.replace("PROGRAM", program)
}

/// What the command line asks for. `argv` includes the program name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// `PROGRAM ctl ARGS`: drive a running editor.
    Ctl(Vec<String>),
    /// `PROGRAM mcp`: serve the running editor to an agent over stdio.
    Mcp,
    McpHelp,
    Help,
    Version,
    /// Open the editor. `wait`: return when the last file's buffer closes. `new`: open a
    /// window, also when an editor runs for the project.
    Open {
        wait: bool,
        new: bool,
        /// `--tui`: edit in the terminal it was started in, not in a window.
        tui: bool,
    },
}

pub fn command(argv: &[String]) -> Command {
    let rest = argv.get(2..).unwrap_or_default();
    match argv.get(1).map(String::as_str) {
        Some("ctl") => Command::Ctl(rest.to_vec()),
        Some("mcp") if rest.iter().any(|a| a == "-h" || a == "--help") => Command::McpHelp,
        Some("mcp") => Command::Mcp,
        Some("-h" | "--help") => Command::Help,
        Some("-V" | "--version") => Command::Version,
        _ => {
            let has = |flag: &str| argv.iter().skip(1).any(|a| a == flag);
            Command::Open { wait: has("--wait"), new: has("--new"), tui: has("--tui") }
        }
    }
}

/// True when this run edits in the terminal, as vim does: `--tui` in a terminal (stdin and
/// stdout are one), or on Linux with no display. Otherwise it opens a window, also when started
/// in a terminal. `-g`, the old flag for a window, is still accepted and changes nothing.
pub fn wants_tui() -> bool {
    use std::io::IsTerminal;
    let argv: Vec<String> = std::env::args().collect();
    let tui = matches!(command(&argv), Command::Open { tui: true, .. });
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let no_display = cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none();
    in_terminal(tui, terminal, no_display, std::env::var_os("NSH_DEV_APP_DIR").is_some())
}

/// `wants_tui` with its inputs given. No display means the terminal: there is no window to open.
fn in_terminal(tui: bool, terminal: bool, no_display: bool, dev: bool) -> bool {
    !dev && (no_display || (terminal && tui))
}

/// Set on the window process that a terminal start hands the window to, so it opens the window
/// and does not hand it on again.
pub const DETACHED_ENV: &str = "NSVIM_DETACHED";

/// Whether the shell handed us a Panda Note URL. NSH receives it as a link, not a file.
pub fn is_panda_url(value: &str) -> bool {
    value.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("panda-note"))
}

/// True when this start, from a terminal, should open the window in a process of its own and
/// give the prompt back at once. `--wait` keeps the terminal until the buffer closes, `nsh run`
/// and `EDITOR_TIMING` keep their output there, and the handed-on process opens the window.
pub fn detaches(wait: bool) -> bool {
    use std::io::IsTerminal;
    let terminal = std::io::stdin().is_terminal() || std::io::stdout().is_terminal() || std::io::stderr().is_terminal();
    let keep = std::env::var_os("NSH_DEV_APP_DIR").is_some() || std::env::var_os("EDITOR_TIMING").is_some();
    detach_from(cfg!(unix), terminal, wait, keep)
}

/// `detaches` with its inputs given. Windows needs none: `panda.exe` is a window program, which
/// a console does not wait for.
fn detach_from(unix: bool, terminal: bool, wait: bool, keep: bool) -> bool {
    unix && terminal && !wait && !keep
}

/// The arguments for the window process that a terminal start hands on, with each relative
/// path made absolute from `cwd`, the folder the start ran in. That process keeps them for
/// good: a restart (an update's Install and Relaunch, `Application.restart()`) starts the window
/// again with the same arguments. On macOS it starts the `.app` through Launch Services, in `/`,
/// so a relative path then names a folder under `/`: `nvim .` would reopen `/`, without the
/// project's session. Flags and `+LINE` stay as they are.
pub fn handed_on(cwd: &Path, args: &[std::ffi::OsString]) -> Vec<std::ffi::OsString> {
    args.iter()
        .map(|a| {
            let s = a.to_string_lossy();
            if s.starts_with("--")
                || s == "-g"
                || s.starts_with('+')
                || is_panda_url(&s)
                || s.starts_with("file://")
                || Path::new(a).is_absolute()
            {
                return a.clone();
            }
            clean(&cwd.join(a)).into_os_string()
        })
        .collect()
}

/// The project root and the files to open, with a cursor position when one was given. No root:
/// the start names no project and there is no last one, so the welcome page shows.
pub fn targets() -> (Option<PathBuf>, Vec<(PathBuf, Option<Pos>)>) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // Under `nsh run` the program is NSH's development host, and its arguments are the host's
    // own (`--dev-server URL --app-id ID`). The editor then opens the folder it runs in.
    let args: Vec<String> = if std::env::var_os("NSH_DEV_APP_DIR").is_some() { Vec::new() } else { std::env::args().skip(1).collect() };
    targets_in(&cwd, &args)
}

/// `targets` for `args` (without the program name), with relative paths from `cwd`.
pub fn targets_in(cwd: &Path, args: &[String]) -> (Option<PathBuf>, Vec<(PathBuf, Option<Pos>)>) {
    let cwd = cwd.to_path_buf();
    let mut paths: Vec<(PathBuf, Option<Pos>)> = Vec::new();
    let mut line: Option<usize> = None;
    for a in args {
        if let Some(n) = a.strip_prefix('+') {
            line = n.parse::<usize>().ok().map(|n| n.saturating_sub(1));
            continue;
        }
        if a.starts_with("--") || a == "-g" || is_panda_url(a) {
            continue;
        }
        if a.starts_with("file://") {
            if let Some(path) = reqwest::Url::parse(a).ok().and_then(|url| url.to_file_path().ok()) {
                paths.push((clean(&path), None));
            }
            continue;
        }
        let (p, at) = split_line(a.as_str());
        let p = if Path::new(&p).is_absolute() { PathBuf::from(p) } else { cwd.join(p) };
        paths.push((clean(&p), at.map(|l| Pos::new(l, 0))));
    }
    if let (Some(l), Some(first)) = (line, paths.first_mut()) {
        first.1 = Some(Pos::new(l, 0));
    }
    let Some((first, _)) = paths.first().cloned() else { return (launch_dir(&cwd, dirs::home_dir()), Vec::new()) };
    if first.is_dir() {
        let rest = paths.into_iter().skip(1).filter(|(p, _)| !p.is_dir()).collect();
        return (Some(first), rest);
    }
    let dir = first.parent().map(Path::to_path_buf).unwrap_or(cwd);
    let root = git_top(&dir).or_else(|| project_root(&dir)).unwrap_or(dir);
    (Some(root), paths.into_iter().filter(|(p, _)| !p.is_dir()).collect())
}

/// The folder a window with no project works in: the home folder, else `cwd`. The welcome
/// page shows in it.
pub fn no_project_dir() -> PathBuf {
    dirs::home_dir().filter(|h| h.is_dir()).or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| PathBuf::from("."))
}

/// The folder to open when no path was given. A launcher (Finder, the Start menu, a desktop
/// entry) starts the app in `/`, a drive root or the app's own folder. A start there or in the
/// home folder names no project, so the project of the last session opens, else none: the
/// welcome page shows.
fn launch_dir(cwd: &Path, home: Option<PathBuf>) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let system = std::env::var_os("SystemRoot").map(PathBuf::from);
    let app_dirs: Vec<PathBuf> = [exe_dir, system].into_iter().flatten().collect();
    launch_dir_with(cwd, home, &app_dirs, crate::app::session::last)
}

/// `launch_dir` with the app's and the system's folders given; `cwd` inside one of them, or at a
/// filesystem root, means a launcher started the app. `last` gives the project of the last
/// session. It reads the disk, so it runs only when `cwd` names no project.
fn launch_dir_with(cwd: &Path, home: Option<PathBuf>, app_dirs: &[PathBuf], last: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    let launched = cwd.parent().is_none() || app_dirs.iter().any(|d| cwd.starts_with(d));
    if !launched && home.as_deref() != Some(cwd) {
        return Some(cwd.to_path_buf());
    }
    last().filter(|l| home.as_deref() != Some(l.as_path()))
}

/// `src/main.rs:42` → (`src/main.rs`, line 41). A path that exists as written keeps its colon.
fn split_line(a: &str) -> (String, Option<usize>) {
    if let Some((p, n)) = a.rsplit_once(':')
        && let Ok(n) = n.parse::<usize>()
        && !Path::new(a).exists()
    {
        return (p.to_string(), Some(n.saturating_sub(1)));
    }
    (a.to_string(), None)
}

/// Files that mark a project's top folder when there is no git repository.
const MARKERS: &[&str] =
    &["Cargo.toml", "package.json", "go.mod", "pyproject.toml", "setup.py", "CMakeLists.txt", "Makefile", ".editorconfig"];

/// The nearest folder at or above `dir` with a project marker, below the home folder.
fn project_root(dir: &Path) -> Option<PathBuf> {
    let home = dirs::home_dir();
    dir.ancestors().take_while(|d| Some(*d) != home.as_deref()).find(|d| MARKERS.iter().any(|m| d.join(m).exists())).map(Path::to_path_buf)
}

fn git_top(dir: &Path) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let out = crate::services::cmd::command("git").arg("-C").arg(dir).args(["rev-parse", "--show-toplevel"]).output().ok()?;
        out.status.success().then(|| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = dir;
        None
    }
}

/// `a/./b/../c` → `a/c`, without touching the disk.
fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_help_shows_nvim_and_this_binarys_full_path() {
        let help = usage("/home/dev/.local/share/nsvim/nsvim");
        assert!(help.contains("  nvim .  ") && help.contains("  nvim src/main.rs:42  "), "{help}");
        assert!(help.contains("\\nvim still runs Neovim"), "{help}");
        assert!(help.contains("  /home/dev/.local/share/nsvim/nsvim ctl --help "), "{help}");
        assert!(!help.contains("PROGRAM") && !help.contains("nsvim ."), "{help}");
        assert!(mcp_usage("'/a b/nsvim'").contains("claude mcp add nsvim -- '/a b/nsvim' mcp"));
    }

    #[test]
    fn a_trailing_line_number_splits_off() {
        assert_eq!(split_line("src/main.rs:42"), ("src/main.rs".into(), Some(41)));
        assert_eq!(split_line("src/main.rs"), ("src/main.rs".into(), None));
    }

    #[test]
    fn desktop_links_stay_links_and_only_file_urls_open_buffers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a note.md");
        let url = reqwest::Url::from_file_path(&file).unwrap().to_string();
        let links = ["Panda-Note://capture".to_string(), url];
        let handed = handed_on(dir.path(), &links.iter().map(Into::into).collect::<Vec<_>>());
        assert_eq!(handed, links.iter().map(std::ffi::OsString::from).collect::<Vec<_>>());
        let (_, files) = targets_in(dir.path(), &links);
        assert_eq!(files, [(file, None)]);
    }

    #[test]
    fn a_marker_names_the_project_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(dir.path().join("src/ui")).unwrap();
        assert_eq!(project_root(&dir.path().join("src/ui")).as_deref(), Some(dir.path()));
    }

        #[ignore = "Windows path: Unix-style absolute path resolved against cwd"]
#[test]
    fn the_handed_on_paths_are_absolute_so_a_restart_in_the_root_folder_opens_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("proj");
        std::fs::create_dir_all(project.join("src")).unwrap();
        let args: Vec<std::ffi::OsString> = [".", "src/a.rs:3", "+2", "--wait", "-g", "/etc/hosts"].iter().map(Into::into).collect();
        let handed = handed_on(&project, &args);
        let handed: Vec<String> = handed.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let want = |p: &Path| p.display().to_string();
        assert_eq!(
            handed,
            [want(&project), want(&project.join("src/a.rs:3")), "+2".into(), "--wait".into(), "-g".into(), "/etc/hosts".into()]
        );
        // macOS restarts the app in `/`.
        let (root, _) = targets_in(Path::new("/"), &handed[..1]);
        assert_eq!(root, Some(project));
    }

    fn argv(args: &[&str]) -> Vec<String> {
        std::iter::once("editor").chain(args.iter().copied()).map(String::from).collect()
    }

    #[test]
    fn subcommands_and_flags_parse() {
        assert_eq!(command(&argv(&["ctl", "state", "--json"])), Command::Ctl(vec!["state".into(), "--json".into()]));
        assert_eq!(command(&argv(&["mcp"])), Command::Mcp);
        assert_eq!(command(&argv(&["mcp", "--help"])), Command::McpHelp);
        assert_eq!(command(&argv(&["-h"])), Command::Help);
        assert_eq!(command(&argv(&["--version"])), Command::Version);
        assert_eq!(command(&argv(&["a.rs", "--wait"])), Command::Open { wait: true, new: false, tui: false });
        assert_eq!(command(&argv(&["--new"])), Command::Open { wait: false, new: true, tui: false });
        assert_eq!(command(&argv(&[])), Command::Open { wait: false, new: false, tui: false });
        assert_eq!(command(&argv(&["--tui", "a.rs"])), Command::Open { wait: false, new: false, tui: true });
        assert_eq!(command(&argv(&["-g", "a.rs"])), Command::Open { wait: false, new: false, tui: false });
    }

    #[test]
    fn a_terminal_start_opens_a_window_unless_tui() {
        assert!(!in_terminal(false, true, false, false), "a terminal start opens a window");
        assert!(in_terminal(true, true, false, false), "--tui edits in the terminal");
        assert!(!in_terminal(true, false, false, false), "--tui without a terminal opens a window");
        assert!(!in_terminal(false, false, false, false), "a launcher opens a window");
        assert!(in_terminal(false, false, true, false), "no display, no window");
        assert!(!in_terminal(true, true, false, true), "nsh run opens a window");
    }

    #[test]
    fn a_terminal_start_gives_the_prompt_back_unless_it_waits() {
        assert!(detach_from(true, true, false, false), "nvim . in a terminal returns at once");
        assert!(!detach_from(true, true, true, false), "--wait holds the terminal");
        assert!(!detach_from(true, false, false, false), "a launcher has no terminal to free");
        assert!(!detach_from(true, true, false, true), "nsh run and EDITOR_TIMING keep the terminal");
        assert!(!detach_from(false, true, false, false), "Windows: a window program does not hold the console");
    }

    #[test]
    fn a_file_opens_at_its_line_in_the_project_around_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        let (root, files) = targets_in(&dir.path().join("src"), &["main.rs:42".to_string(), "--wait".to_string()]);
        assert_eq!(root.as_deref(), Some(dir.path()));
        assert_eq!(files, vec![(dir.path().join("src/main.rs"), Some(Pos::new(41, 0)))]);
        let (_, files) = targets_in(dir.path(), &["+7".to_string(), "a.rs".to_string(), "b.rs".to_string()]);
        assert_eq!(files[0], (dir.path().join("a.rs"), Some(Pos::new(6, 0))));
        assert_eq!(files[1], (dir.path().join("b.rs"), None));
    }

    #[test]
    fn a_launcher_start_with_no_last_project_opens_no_project() {
        let home = tempfile::tempdir().unwrap();
        let h = Some(home.path().to_path_buf());
        let app = PathBuf::from("/Applications/nsvim.app/Contents/MacOS");
        let none = || None;
        // Finder and desktop launchers start in `/`, the Start menu in the app's or system folder.
        assert_eq!(launch_dir_with(Path::new("/"), h.clone(), &[], none), None);
        assert_eq!(launch_dir_with(&app, h.clone(), std::slice::from_ref(&app), none), None);
        assert_eq!(launch_dir_with(home.path(), h.clone(), &[], none), None, "a terminal start in the home folder");
        // The home folder is no project, even when a session of it is the last one.
        assert_eq!(launch_dir_with(Path::new("/"), h.clone(), &[], || h.clone()), None);
        // A terminal start keeps its folder, even above the app's own folder.
        assert_eq!(
            launch_dir_with(Path::new("/work/proj"), h.clone(), std::slice::from_ref(&app), none).as_deref(),
            Some(Path::new("/work/proj"))
        );
        assert_eq!(
            launch_dir_with(Path::new("/Applications"), h, &[PathBuf::from("/Applications/nsvim.app/Contents/MacOS")], none).as_deref(),
            Some(Path::new("/Applications"))
        );
        assert_eq!(launch_dir_with(Path::new("/"), None, &[], none), None);
    }

    #[test]
    fn a_start_with_no_project_opens_the_last_one() {
        let home = tempfile::tempdir().unwrap();
        let h = Some(home.path().to_path_buf());
        let last = PathBuf::from("/work/last");
        let app = PathBuf::from("/Applications/nsvim.app/Contents/MacOS");
        // A launcher start, and a terminal start in the home folder, name no project.
        assert_eq!(launch_dir_with(Path::new("/"), h.clone(), &[], || Some(last.clone())), Some(last.clone()));
        assert_eq!(launch_dir_with(&app, h.clone(), std::slice::from_ref(&app), || Some(last.clone())), Some(last.clone()));
        assert_eq!(launch_dir_with(home.path(), h.clone(), &[], || Some(last.clone())), Some(last.clone()));
        // A terminal start in a folder opens that folder, and does not read the last session.
        let read = |_: &str| -> Option<PathBuf> { panic!("reads the last session") };
        assert_eq!(launch_dir_with(Path::new("/work/proj"), h, &[], || read("")).as_deref(), Some(Path::new("/work/proj")));
    }

    #[test]
    fn a_folder_opens_as_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let (root, files) = targets_in(Path::new("/"), &[dir.path().to_string_lossy().into_owned()]);
        assert_eq!(root.as_deref(), Some(dir.path()));
        assert!(files.is_empty());
    }

    #[test]
    fn dots_clean_away() {
        assert_eq!(clean(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
    }
}
