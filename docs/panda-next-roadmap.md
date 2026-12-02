# Panda Desktop Next roadmap

Build a Panda Desktop client on top of the NsVim native app and keep its editor core available.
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
- [ ] Add notebook move actions when the server exposes a move endpoint.
- [x] Add a Markdown preview for headings, lists, quotes, and fenced code blocks.
- [x] Add Markdown formatting snippets, link insertion, and attachment upload.
- [ ] Match selection-aware rich formatting and the remaining Panda editor actions.

## Tasks and synchronization

- [x] Load tasks and create tasks.
- [x] Complete and reopen tasks through Panda Server.
- [x] Filter tasks by inbox, today, upcoming, completed, and trash.
- [x] Restore tasks from trash and display due dates and priority.
- [x] Edit task notes, due dates, priority, and linked notes.
- [x] Move tasks to trash and load all task pages.
- [x] Persist per-server credentials securely across launches.
- [ ] Add incremental refresh for large workspaces.

## Product finish

- [x] Open the notes workspace by default and keep the Vim editor available as a second workspace.
- [ ] Match Panda Desktop's navigation, command shortcuts, settings, and light/dark themes.
- [x] Replace the upstream NsVim artwork and rebrand platform installer labels and release assets.
- [x] Point in-app release checks and update archives at the Panda Desktop Next GitHub repo.
- [ ] Add API fixture coverage, app workflow coverage, and a Windows/macOS/Linux build check.
