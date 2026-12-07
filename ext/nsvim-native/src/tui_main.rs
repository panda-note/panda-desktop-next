//! `panda-tui`: Windows needs a separate console program because `panda.exe` opens a window.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[path = "tui.rs"]
mod tui;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().collect();
    match nsvim_native::args::command(&argv) {
        nsvim_native::args::Command::Help => {
            print!("{}", nsvim_native::args::usage(&nsvim_native::args::program()));
            std::process::ExitCode::SUCCESS
        }
        nsvim_native::args::Command::Version => {
            println!("Panda Desktop Next {}", env!("CARGO_PKG_VERSION"));
            std::process::ExitCode::SUCCESS
        }
        _ => tui::main(),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn main() {}
