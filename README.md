# Panda Note

A native Panda Server notes client on NSH (packaging id `org.panda-note.desktop-next`).
It embeds an editor core and opens notes by default — an independent app, not an NsVim fork brand.

## Current workspace

- Connect to a Panda Server API endpoint with an API token.
- Browse notebooks and notes, search notes, filter by tags, and pin notes.
- Create and rename notebooks, move notes to trash, and restore them.
- Edit Markdown notes with debounced server saves.
- Preview Markdown headings, lists, quotes, and fenced code blocks.
- Recover local drafts after a restart and create a conflict copy when the server revision changes.
- Create, filter, edit, complete, and restore synced tasks, including due dates and priority.
- Open the original Vim editor from the notes workspace.

The server address defaults to `http://127.0.0.1:8787/api/v1`; up to eight recently used
addresses are remembered between launches. The API token stays in memory for the current app
session. Paste it again after restarting the app.

See [the implementation roadmap](docs/panda-next-roadmap.md) for remaining work toward feature
parity with Panda Desktop.

For Windows setup, development commands, code locations, and debugging notes, see
[Panda Note development and debugging](docs/panda-development.md).

## Build from source

Use the Rust toolchain in `rust-toolchain.toml` and install the
[NSH CLI](https://nsh.dev/docs/installation). On Linux, install GTK 4 development packages.
On Windows, use a terminal with the MSVC build tools.

```powershell
cargo check -p nsvim-native --lib --bins
nsh check
nsh build
```

The app bundle uses the existing `nsvim` executable and keeps the upstream code editor available
as an optional workspace.

## Upstream

Panda Desktop Next is based on [huacnlee/nsvim](https://github.com/huacnlee/nsvim). It uses the
Panda Server HTTP API and does not require a local checkout of Panda Desktop.
