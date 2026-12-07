# Product

<!-- impeccable:product-schema 1 -->

## Platform

Panda Note is a native desktop application for Linux, macOS, and Windows. It builds on the NSH
runtime and an embedded editor core. The notes screen is the default; the code editor remains
available as an optional mode inside the same app.

## Product Purpose

Panda Note gives Panda Server users a fast desktop client for their notes and tasks. It keeps
note content on the user's Panda Server, supports recoverable local drafts, and keeps an editor
available for code.

## Primary Capabilities

- Connect to a Panda Server API URL with a bearer API token (an *instance*).
- Browse notes by nested notebook, search, tags, pinned state, archive, and trash.
- Create, edit, tag, pin, archive, trash, and restore notes.
- Save Markdown notes with server revisions, ETags, content hashes, and edit leases.
- Recover local drafts after restart and preserve drafts when the server reports a revision
  conflict.
- Create, nest, rename, and delete empty notebooks, and move notes between notebooks.
- List, create, edit, complete, reopen, trash, and restore tasks.
- Switch to the optional code editor mode.
- Use the desktop application on Linux, macOS, and Windows.

## Data and Network

Panda Server is the source of truth for notebooks, notes, and tasks. Network and disk work runs
outside the UI thread. Local note drafts are stored under the operating system's local
application data directory and removed after a successful server save. The app remembers recent
server URLs and stores each server's API token in the operating system credential store.

## Concepts: instance vs workspace

These terms are easy to mix up across the GPUI Panda Note client and this NSH app:

| Term | Meaning here |
| --- | --- |
| **Instance** | A saved server connection: API URL + API token (+ device / local cache in the GPUI app). In this app, *saved server profiles* (recent URLs + vaulted tokens) are the instance equivalent. |
| **Server profile / connection** | Same layer as instance: credentials to talk to one Panda Server. |
| **Workspace (`<Workspace>`)** | NSH editor-session shell (keys, window, theme). Not a Panda Server instance. |
| **Library (nav)** | Notes / Tasks mode switcher in the left pane. Not an instance. |

**Workspace ≠ instance.** Instance ≈ saved server + credential profile.

## Product Boundaries

- The first release targets users who already have a Panda Server and API token.
- The note editor edits Markdown directly, previews common blocks, inserts formatting/link
  snippets, and uploads attachments. Selection-aware formatting is not yet implemented.

## Brand Commitments

- Name: **Panda Note** (NSH-native client; packaging id `org.panda-note.desktop-next`).
- Distinct from upstream NsVim and from the older GPUI `panda-desktop` codebase.
- Repository: `panda-note/panda-desktop-next`.
- Voice: plain, short, technical, no hype.
- Interface copy: sentence case for labels, hints, and states.
- Colours come from the Panda Note theme tokens.
- On-disk draft/config folders may still use the legacy `Panda Desktop Next` path for
  compatibility.

## Parity gaps vs GPUI Panda Note

Practical alignment today (three-pane nav / list / editor, connect, notebooks, tasks, drafts):

- No named instances with `device_id` / per-instance SQLite cache UI (URL list + vault only).
- No dedicated Instances window; connect UI lives in the left nav.
- No agent organize/tidy flows, command palette parity, or full status-bar instance switcher.
- Editor mode is optional in-app, not a separate Vim product brand.

## Product Principles

1. Keep user data on their Panda Server.
2. Preserve local drafts when a network save fails or conflicts.
3. Keep the notes screen quick to open and simple to use.
4. Keep the code editor available without making it the primary experience.
