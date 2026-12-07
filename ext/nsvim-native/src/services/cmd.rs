//! Starting console programs from the GUI binary on Windows.
//!
//! `nsvim.exe` is a window subsystem program. Spawning `git`, `rg`, `cmd`, curl or an LSP
//! without `CREATE_NO_WINDOW` briefly allocates a black console for each child. Helpers here
//! set that flag so background work stays invisible.

use std::ffi::OsStr;
use std::process::Command;

/// `CREATE_NO_WINDOW` — no console for the child of a GUI process.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// `DETACHED_PROCESS` — child outlives the parent without a console.
#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Like [`Command::new`], but console children do not flash a window on Windows.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    no_window(&mut cmd);
    cmd
}

/// Suppress a console window for an already-built [`Command`] (Windows only).
pub fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd;
}

/// No console, and detached from the parent (for update helpers that outlive the editor).
pub fn no_window_detached(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    let _ = cmd;
}
