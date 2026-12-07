# Install Panda Desktop Next

These installers are for Panda Desktop Next, a Panda Server notes workspace built on the
NsVim native app. The Code editor workspace remains available in the app.

Panda Desktop Next releases are at <https://github.com/panda-note/panda-desktop-next/releases>. The installers download a release
and verify it with the release's `SHA256SUMS` before they install it. They run as the current
user and do not need administrator access.

Release builds are for:

- macOS 14 or later, Apple silicon and Intel.
- Linux x86_64 and ARM64, with GTK 4.14 or later.
- Windows x86_64.

## macOS and Linux

```sh
curl -fsSL https://raw.githubusercontent.com/panda-note/panda-desktop-next/main/scripts/install.sh | sh
```

The same POSIX shell installer finds macOS or Linux and the CPU. Give options after `sh -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/panda-note/panda-desktop-next/main/scripts/install.sh | sh -s -- --version 0.4.0 --dir ~/opt
```

| Option | Variable | Default |
| --- | --- | --- |
| `--version VERSION` | `NSVIM_VERSION` | the latest release |
| `--dir DIRECTORY` | `NSVIM_INSTALL_DIR` | `~/Applications` on macOS, `~/.local` on Linux |
| `--bin-dir DIRECTORY` | `NSVIM_BIN_DIR` | `~/.local/bin` |

The installer writes the command `nsvim` in the bin folder: a two-line script that runs the
program by its full path. Terminals, TUIs, scripts and AI agents run `nsvim` like any other
command. If the folder is not on `PATH`, the installer says so. A `nsvim` there that the installer
did not write stays as it is.

To upgrade, run the installer again. Close NsVim first.

### What the installer puts on macOS

- `~/Applications/PandaDesktopNext.app`: the app. Open it from Finder or Launchpad. The program is
  `~/Applications/PandaDesktopNext.app/Contents/MacOS/nsvim`.

The release app has an ad hoc signature. It does not have a Developer ID signature, and Apple did
not notarize it. `curl` does not mark the download as quarantined, so macOS opens the app. The
installer does not change Gatekeeper.

### What the installer puts on Linux

`--dir` is a prefix. With the default prefix `~/.local`:

- `~/.local/share/nsvim/`: the program `nsvim` and its interface in `nsh/`.
- `~/.local/share/applications/nsvim.desktop`: the entry for the app launcher.
- `~/.local/share/icons/hicolor/scalable/apps/nsvim.svg`: the icon.

With another prefix, put its `share` folder on `XDG_DATA_DIRS`, so that launchers find the
desktop entry. Install GTK 4.14 or later from your distribution. The installer does not change
your package manager or your shell configuration.

The program reads its interface from `nsh/bundle.nshc` next to it. Keep the folder whole.

### The first launch

Open NsVim from the app launcher (Finder on macOS), or from a terminal:

```sh
nsvim .
```

The first launch runs a short setup. Its terminal step adds shell aliases, so `nvim`, `vim` and
`vi` open NsVim. `\nvim` still runs Neovim. The step also sets `$EDITOR` and git's editor. Each
of them names the program by its full path, so an upgrade in the same folder keeps them working.
Open a new terminal after setup, then:

```sh
nvim .                  # this folder as the project
nvim src/main.rs:42     # a file, at line 42
```

Scripts and AI agents do not see shell aliases. They run `nsvim`, or the program by its full path.
`nvim --help` prints it.

## Windows

```powershell
irm https://raw.githubusercontent.com/panda-note/panda-desktop-next/main/scripts/install.ps1 | iex
```

To give options, download the script and run it:

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/panda-note/panda-desktop-next/main/scripts/install.ps1 -OutFile "$env:TEMP\panda-desktop-install.ps1"
& "$env:TEMP\panda-desktop-install.ps1" -Version 0.2.6 -InstallDir "$env:LOCALAPPDATA\Programs\Panda Desktop Next"
```

To install from a local Windows release, keep the ZIP and its `.sha256` file together:

```powershell
./install.ps1 -ArchivePath ./nsvim-0.2.6-x86_64-pc-windows-msvc.zip
```

The Windows setup program registers `panda-note://capture` for the current user. The
PowerShell installation registers it on the first app launch. Use the link to open Quick
Capture from another app. While Panda Note is running, Ctrl+Shift+Space opens Quick Capture.

`NSVIM_VERSION` and `NSVIM_INSTALL_DIR` set the same defaults. The default folder is
`%LOCALAPPDATA%\Programs\Panda Desktop Next`. The PowerShell installer adds a Start menu
shortcut and the program folder to the user `PATH`. Give `-NoModifyPath`, or set
`NSVIM_NO_MODIFY_PATH=1`, to leave `PATH` alone. Run `panda.exe` for the desktop app or
`panda-tui.exe` for the terminal editor.

To upgrade, close NsVim and run the installer again. If the PowerShell policy stops scripts,
download the Windows ZIP from the release page and extract it.


## Updates

The NsVim window checks for a new release each time it starts. When there is one, a window
shows the new version: Install Update, Skip This Version or Remind Me Later. Install Update
downloads the release, then Install and Relaunch replaces NsVim and starts it again, and Install
on Quit replaces it when you quit. Select "Automatically download and install updates in the
future" to get later releases without the question: NsVim downloads them and installs them when
you quit. To check now, choose "Check for updates…" in the command palette, NsVim ›
Check for Updates… in the menu, or run `:Update`.

This works for copies the installers put in place. A build from source or a copy from mise is
left alone and updates the way it was installed. In the terminal editor, NsVim looks for a new
release on GitHub once a day and says so on the command line. Run `:Update` there to install
it: NsVim closes, the installer runs into the same folder, and NsVim starts again. Save your
files first; `:Update` will not close unsaved buffers.

To turn off the check at startup, set

```toml
[update]
check = false
```

in `config.toml`. Close any other NsVim windows before you update on Windows, which cannot
replace a program that is running.

## mise

mise can install the release archive, but it puts the program in a folder with the version in
its name. The aliases name that folder, so they break after `mise upgrade`. Use the installers.

## Build from source

You need Rust, the [NSH CLI](https://nsh.dev/docs/installation) **0.7.x** (same minor as the
`nsh-*` crates in `ext/nsvim-native`; currently **0.7.2**), and on Linux the GTK 4 development
packages (`libgtk-4-dev` on Debian and Ubuntu). Prefer `nsh run` for day-to-day development: it
rebuilds the TSX bundle and starts the window. Use `nsh build` when you need a durable
`nsvim` + `nsh/` layout under `CARGO_TARGET_DIR`.

```sh
git clone https://github.com/panda-note/panda-desktop-next && cd panda-desktop-next
cargo build --release --locked
nsh build --release -o target/release/nsh
target/release/nsvim .
```

`cargo build` makes the program `target/release/nsvim`. `nsh build` compiles the interface
(`App.tsx`) to `nsh/bundle.nshc` next to it. The bundle path must sit beside the executable:
with `CARGO_TARGET_DIR=D:\panda-next-debug`, that is `D:\panda-next-debug\debug\nsh` (not
`D:\panda-next-debug\nsh`). `cargo install` alone does not make a program that runs, because it
installs only the executable.

On Windows, `scripts/dev-build.ps1` sets `CARGO_TARGET_DIR` (default `D:\panda-next-debug`) and
runs `nsh build -o $CARGO_TARGET_DIR\debug\nsh` with a 0.7.2 CLI when present.

On macOS, the program reads the interface from `Resources/nsh` two folders up, as in an app
bundle. Write it with `nsh build --release -o target/Resources/nsh`.

## Release archives

Each release has these archives and one `SHA256SUMS` file:

| Archive | Contents |
| --- | --- |
| `nsvim-VERSION-x86_64-unknown-linux-gnu.tar.gz` | `nsvim`, `nsh/`, `packaging/nsvim.desktop`, `packaging/nsvim.svg`, `LICENSE`, `README.md` |
| `nsvim-VERSION-aarch64-unknown-linux-gnu.tar.gz` | the same, for ARM64 |
| `nsvim-VERSION-aarch64-apple-darwin.tar.gz` | `PandaDesktopNext.app` (the interface is in `Contents/Resources/nsh/`), `LICENSE`, `README.md` |
| `nsvim-VERSION-x86_64-apple-darwin.tar.gz` | the same, for Intel |
| `nsvim-VERSION-x86_64-pc-windows-msvc.zip` | `panda.exe`, `panda-tui.exe`, `nsh\`, `LICENSE`, `README.md` |

To install by hand, download the archive for your system, check its SHA-256 against
`SHA256SUMS`, and extract it. Keep `nsh/` next to the program.

## A link from an earlier setup

An earlier setup made the command `nsvim` as a link in `~/.local/bin`. The installer replaces
that link with its script.

## Uninstall

Close NsVim, then remove what the installer added:

- macOS: `~/Applications/PandaDesktopNext.app`.
- Linux: under the prefix, `share/nsvim/`, `share/applications/nsvim.desktop` and
  `share/icons/hicolor/scalable/apps/nsvim.svg`.
- Windows: the install folder and the NsVim Start menu shortcut.

Your settings, session, undo history and recovery files stay. On Linux, they are in
`~/.config/nsvim` and `~/.local/state/nsvim`. The first-run setup can add lines to your shell startup file
(after `# Added by NsVim's setup`) and set git's editor. Remove them yourself if you no longer
want them.
