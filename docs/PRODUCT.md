# Product

<!-- impeccable:product-schema 1 -->

## Platform

Panda Desktop Next is a native desktop application for Linux, macOS, and Windows. It builds on
the NsVim native editor and NSH runtime. The notes workspace is the default screen; the editor
remains available as a second workspace.

## Product Purpose

Panda Desktop Next gives Panda Server users a fast desktop workspace for their notes and tasks.
It keeps note content on the user's Panda Server, supports recoverable local drafts, and keeps
an editor available for code.

## Primary Capabilities

- Connect to a Panda Server API URL with a bearer API token.
- Browse notes by nested notebook, search, tags, pinned state, archive, and trash.
- Create, edit, tag, pin, archive, trash, and restore notes.
- Save Markdown notes with server revisions, ETags, content hashes, and edit leases.
- Recover local drafts after restart and preserve drafts when the server reports a revision
  conflict.
- Create, nest, rename, and delete empty notebooks, and move notes between them.
- List, create, edit, complete, reopen, trash, and restore tasks.
- Switch to the upstream NsVim editor workspace.
- Use the desktop application on Linux, macOS, and Windows.

## Data and Network

Panda Server is the source of truth for notebooks, notes, and tasks. Network and disk work runs
outside the UI thread. Local note drafts are stored under the operating system's local
application data directory and removed after a successful server save. The app remembers recent
server URLs and stores each server's API token in the operating system credential store.

## Product Boundaries

- The first release targets users who already have a Panda Server and API token.
- The note editor edits Markdown directly, previews common blocks, inserts formatting/link
  snippets, and uploads attachments. Selection-aware formatting is not yet implemented.

## Brand Commitments

- Name: Panda Desktop Next.
- Repository: `panda-note/panda-desktop-next`.
- Voice: plain, short, technical, no hype.
- Interface copy: sentence case for labels, hints, and states.
- Colours come from the Panda Desktop Next theme tokens.

## Product Principles

1. Keep user data on their Panda Server.
2. Preserve local drafts when a network save fails or conflicts.
3. Keep the notes workspace quick to open and simple to use.
4. Keep the existing editor available without making it the primary experience.
