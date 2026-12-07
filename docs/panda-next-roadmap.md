# Panda Note (NSH) roadmap

Build an independent Panda Note desktop client on NSH and keep an optional editor mode available.
Use Panda Server's HTTP API as the source of truth. Run network and disk work off the UI thread.

## Notes workspace

- [x] Connect to a Panda Server API URL with an API token.
- [x] Browse notes by notebook and search the server.
- [x] Filter the loaded notes by tag and pinned state.
- [x] Search the global task list and refresh the active workspace.
- [x] Create notes and edit their title and Markdown body.
- [x] Debounce saves and carry etags, revisions, content hashes, and edit leases.
- [x] Keep local drafts on disk and recover them when a note is reopened.
- [x] Keep a local draft and create a conflict note after a revision conflict.
- [x] Remember up to eight recently used server addresses between launches.
- [x] Store API tokens in the operating system credential vault.
- [x] Keep entered API tokens isolated by server for the current session.
- [x] Add notebook creation, rename, and note move actions.
- [x] Create nested notebooks under the selected notebook.
- [x] Add tag editing, trash, and restore actions.
- [x] Add archive and unarchive actions and permanent deletion from trash.
- [x] Add a global Archive view and retain the archive state in the note list.
- [x] Add deletion for empty notebooks (the server rejects non-empty notebooks and the inbox).
- [x] Reorder sibling notebooks with the server's complete-set reorder endpoint.
- [x] Add a rich Markdown editor with selection-aware headings, inline marks, quotes, lists, and links.
- [x] Add a full Markdown preview, link insertion, and attachment upload.
- [x] Add a quick-capture flow that saves directly into the selected or default notebook.
- [x] Paste clipboard images into notes through Panda Server resource uploads.
- [x] Clean Markdown spacing and trailing whitespace from the editor toolbar.
- [x] Add workspace shortcuts for new note, refresh, Quick Capture, and image paste.
- [x] Add a Panda workspace preference for permanent-delete confirmation.

## Tasks and synchronization

- [x] Load tasks and create tasks.
- [x] Complete and reopen tasks through Panda Server.
- [x] Filter tasks by inbox, today, upcoming, completed, and trash.
- [x] Restore tasks from trash and display due dates and priority.
- [x] Edit task notes, due dates, priority, and linked notes.
- [x] Move tasks to trash and load all task pages.
- [x] Persist per-server credentials securely across launches.
- [x] Add per-server incremental sync cursors and recover from server sync-epoch compaction.
- [x] Apply remote memo, notebook, and task changes without reloading every workspace list.

## Product finish

- [x] Open the notes workspace by default and keep the Vim editor available as a second workspace.
- [x] Define Panda light and dark palettes and follow the app's active color scheme.
- [x] Open the app's appearance and editor settings from the Panda workspace.
- [x] Match Panda Desktop's workspace-level command shortcuts and add Panda-specific settings.
- [x] Replace the upstream NsVim artwork and rebrand platform installer labels and release assets.
- [x] Point in-app release checks and update archives at the Panda Desktop Next GitHub repo.
- [x] Add Panda sync API fixture and state-merge coverage.
- [ ] Add a full headless Panda app workflow test after the NSH runner can pass children into `Workspace` reliably. (`ext/nsvim-native/tests/panda_smoke.rs` covers SmokePanda `createRichEditor` compile + connect-chrome text when Headless starts; Windows PrintWindow verified "Panda Note" / Connect UI after the string-plugin panic fix.)
- [x] Single notes title bar (DRAG + OS controls); brand as Panda Note; label server profiles as instances.
- [x] Keep the existing Linux/macOS/Windows CI compile checks for each desktop target.
