# Inkpad: what it is and where it's going

## In one paragraph

Inkpad is a local desktop notes app for Linux and macOS, written in Rust with egui. It looks like a calm black and white editor, keeps every note as a plain Markdown file in a folder you choose, and adds three things normal notes apps don't have: code blocks you can run, network diagrams with animated packets, and database diagrams that export SQL. Because the notes are just files, any sync tool can keep them up to date across devices. The app itself checks GitHub for new versions so every install stays current.

## What it does today

**Writing**
- Folders in the sidebar, notes inside them, tabs for open notes
- Live Markdown styling: headings, bold, italic, strikethrough, inline code, links, bullet and numbered lists, checklists (Ctrl+Enter ticks), quotes, dividers
- Formatting toolbar and shortcuts (F1 shows them all)
- Search across titles and contents
- Autosave a moment after you stop typing, and on close
- Deleted notes go to a `.trash` folder, saves go through a temp file so a crash can't corrupt a note
- Dark mode by default, light mode with one click

**Code**
- Code blocks with Dracula colours for C, Rust, Python, Bash and JavaScript
- A Run button on each block (or Ctrl+R): compiles if needed, runs with a time limit, shows output and errors in a panel at the bottom, with a stdin box for programs that read input

**Diagrams** (stored as small readable text blocks inside the note)
- Network: PCs, laptops, servers, phones, printers, routers, switches, firewalls, access points and an internet cloud. Link them, set IPs, and ping between devices to watch a packet travel hop by hop. Different subnets without a router fail with an explanation.
- Database: tables with typed columns, primary keys, unique, nullable and foreign keys, crow's-foot relationship lines, broken references in red, Copy SQL for CREATE TABLE statements
- Diagrams open inline in the note. Source switches to the text, Pop out opens a separate window.

**AI assistant**
- A chat panel on the right (Ctrl+L) that talks to a local model through the OpenAI chat API (llama.cpp, LM Studio, Ollama). Address, model and key are set in Settings and stored per computer.
- The model gets the note, the selection, the list of fenced blocks and what is selected in a diagram. It answers with tags (`<replace_selection>`, `<replace_block n="2">`, `<append>`, `<replace_note>`, `<new_note title="..">`), which works with small models that have no tool calling. Changes go straight into the note and every answer has an Undo.
- Network blocks the AI wrote are tidied: overlapping devices are spread out.

**Links and export**
- `[[Note title]]` links with Ctrl+click, backlinks under the title, and link updates on rename (`src/links.rs`)
- PDF, print, Word and PNG export (`src/export/`): the note is parsed into blocks, laid out into pages of drawing operations, then written as PDF (own small writer, fonts embedded) or drawn with tiny-skia. Word gets the blocks directly. Diagrams are drawn by `export/diagram.rs`, a print version of the editors.

**Keyboard**
- Command palette (Ctrl+P) lists every action and every note. F1 lists all shortcuts.

**Safety**
- File names with `/`, `\` or a leading dot are refused, so a title can't write outside the notes folder (path traversal)
- Code only runs when you press Run
- The update check only reads GitHub's public release info and never downloads or installs anything by itself

## Where the data lives

| What | Where | Synced? |
|---|---|---|
| Notes | the notes folder you pick in Settings (default `~/Notes`), one `.md` file per note, one subfolder per folder | yes, that's the point |
| Deleted notes | `.trash` inside the notes folder | yes |
| Open tabs, theme, chosen folder, update setting, AI server settings | `~/.config/inkpad` on Linux, `~/Library/Application Support/inkpad` on macOS | no, each computer keeps its own |

## The cloud plan

Goal: the same notes on the Mac and the ThinkPad, always up to date, and still usable offline.

Chosen approach: **Google Drive**, because that's where there's the most storage.

- **Mac:** Google Drive for desktop syncs `My Drive/Notes`. In Inkpad's Settings (gear icon) click "Use Google Drive". Set Drive to Mirror files, or make the Notes folder available offline, so notes open without internet.
- **CachyOS ThinkPad:** Google has no Linux app, so `rclone bisync` keeps `~/Notes` and `My Drive/Notes` in sync every 3 minutes through a systemd user timer. Exact setup is in the README.
- **Offline:** both machines always have a full local copy. Changes upload the next time there's a connection.
- **Conflicts:** editing the same note on both machines before they sync keeps both versions (one gets `.conflict` in its name). Different notes never clash.

Alternatives kept in mind:
- **Syncthing + home server:** no account and no third-party storage. The home server becomes the always-on hub, and Tailscale makes it reachable from anywhere. A good move once the homelab runs.
- **Nextcloud** on the home server, if a web interface and phone app become important.
- iCloud was ruled out because it has no Linux client.

## Updates and releases

- On start (at most twice a day) Inkpad asks GitHub for the latest release of the repository set in `src/update.rs`. If it's newer than the running version, a card in the sidebar says so with a button to the release page. Settings has a switch to turn this off and a Check now button.
- Releasing: `./scripts/release.sh 0.2.0` bumps the version, runs the tests, commits, tags and pushes. GitHub Actions then builds Linux (x86_64 tar.gz) and macOS (Apple Silicon and Intel `.app` zips) and publishes them on a GitHub release with generated notes.
- macOS builds aren't signed with an Apple Developer certificate, so the first launch needs right-click → Open (or `xattr -dr com.apple.quarantine Inkpad.app`).

## Code map

| File | Job |
|---|---|
| `src/main.rs` | window, sidebar, tabs, toolbar, editor, dialogs, shortcuts, diagram hosting |
| `src/store.rs` | everything on disk: folders, notes, safe names, trash, search |
| `src/markdown.rs` | Markdown → styled text, code highlighting, code and diagram block helpers |
| `src/runner.rs` | runs code blocks in the background with time limits |
| `src/diagram/network.rs` | network editor, its text format, routing and packet animation |
| `src/diagram/db.rs` | database editor, its text format, SQL export |
| `src/diagram/canvas.rs` | shared pan/zoom, grid, colours |
| `src/diagram/mod.rs` | glue between a note's text block and an editor |
| `src/config.rs` | per-computer settings and session |
| `src/update.rs` | GitHub release check |
| `src/ai.rs` | OpenAI style chat client for local servers, streaming on a thread |
| `src/links.rs` | note links: parse, resolve, rename |
| `src/export/` | PDF, Word and PNG export |
| `src/chat.rs` | AI panel, system prompt, note context, parsing and applying the model's changes |
| `src/theme.rs` | colours, fonts, drawn icons, custom widgets |

## Ideas for later

- A proper `.dmg` for macOS
- Test the Windows installer, the AppImage and the rpm on real machines
- Signed and notarised macOS builds (needs an Apple Developer account)
- Export to HTML
- Images in notes (paste or drag in)
- More diagram kinds (flowcharts, sequence diagrams)
- Optional end-to-end encryption of the notes folder before it goes to Google Drive
