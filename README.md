# Inkpad

A local notes app in Rust: black and white, folders, tabs, Markdown formatting and Dracula-highlighted code blocks.

![Inkpad in dark mode](docs/screenshot-run.png)

![Network diagram inside a note](docs/screenshot-network.png)

Your notes are plain `.md` files in `~/Notes`. Folders in the sidebar are real folders on disk. You can open the same files in Obsidian, edit them in any editor and sync them with Git or Syncthing.

## Download

Get the latest version from the [Releases page](https://github.com/ScaveRace/inkpad/releases/latest). Replace `X.Y.Z` below with the version number shown there.

**CachyOS / Arch**
```bash
sudo pacman -U https://github.com/ScaveRace/inkpad/releases/download/vX.Y.Z/inkpad-bin-X.Y.Z-1-x86_64.pkg.tar.zst
```

**Ubuntu / Debian** (Ubuntu 22.04 and newer)
```bash
wget https://github.com/ScaveRace/inkpad/releases/download/vX.Y.Z/inkpad_X.Y.Z-1_amd64.deb
sudo apt install ./inkpad_X.Y.Z-1_amd64.deb
```

**Other Linux (x86_64):** download `inkpad-vX.Y.Z-linux-x86_64.tar.gz`, unpack it and run `./inkpad`.

**macOS:** download `inkpad-vX.Y.Z-macos-apple-silicon.zip` for M1 and later, or `inkpad-vX.Y.Z-macos-intel.zip` for older Macs.

**Not tested yet:** the files below are built with every release, but nobody has tried them on a real machine. Please open an issue if something doesn't work.

- **Windows:** `inkpad-vX.Y.Z-windows-x86_64-setup.exe` installs Inkpad with a Start menu entry. `inkpad-vX.Y.Z-windows-x86_64.exe` runs without installing. Windows may warn that the app is from an unknown publisher (it isn't signed). Click More info, then Run anyway.
- **Any Linux (AppImage):** download `inkpad-vX.Y.Z-linux-x86_64.AppImage`, make it executable with `chmod +x` and run it.
- **Fedora / openSUSE:** `sudo dnf install ./inkpad-X.Y.Z-1.x86_64.rpm`

On macOS, unzip it and move `Inkpad.app` to Applications. The app isn't signed with an Apple certificate, so the first time you open it, right-click it and choose **Open**, then confirm. After that it opens normally. If macOS still refuses, run `xattr -dr com.apple.quarantine /Applications/Inkpad.app`.

To update, install the new version the same way. Inkpad shows a card in the sidebar when one is out.

## Build and run

You only need Rust.

**CachyOS / Arch**
```bash
sudo pacman -S rustup
rustup default stable
```

**macOS**
```bash
xcode-select --install          # if you don't have it yet
brew install rustup
rustup default stable
```

**Then, in this folder**
```bash
cargo run --release              # first build takes a few minutes
cargo install --path .           # optional: installs `inkpad` into ~/.cargo/bin
```

To use another notes folder, click the gear at the bottom of the sidebar and enter a path. The choice is remembered per computer. Your open tabs and theme are also stored per computer (in `~/.config/inkpad` on Linux, `~/Library/Application Support/inkpad` on macOS), never in the notes folder, so syncing never mixes them up.

## Sync with Google Drive

**macOS** — install Google Drive for desktop and sign in. In Inkpad, open the gear and click **Use Google Drive (My Drive/Notes)**. In Drive's settings choose **Mirror files**, or right-click the Notes folder and make it available offline, so notes open instantly without internet.

**CachyOS / Linux** — Google has no Linux app, so rclone keeps `~/Notes` and `My Drive/Notes` in sync every few minutes.

```bash
sudo pacman -S rclone
rclone config                 # n (new) → name: gdrive → storage: drive → scope: 1 (full access) → sign in in the browser
rclone mkdir gdrive:Notes
rclone bisync ~/Notes gdrive:Notes --exclude ".*.md.tmp" --resync   # first time only
```

Then let systemd run it every 3 minutes:

```ini
# ~/.config/systemd/user/notes-sync.service
[Unit]
Description=Sync notes with Google Drive

[Service]
Type=oneshot
ExecStart=/usr/bin/rclone bisync %h/Notes gdrive:Notes --exclude ".*.md.tmp"
```

```ini
# ~/.config/systemd/user/notes-sync.timer
[Timer]
OnBootSec=1min
OnUnitActiveSec=3min

[Install]
WantedBy=timers.target
```

```bash
systemctl --user enable --now notes-sync.timer
journalctl --user -u notes-sync -n 20      # see the last sync
```

If you edit the same note on both machines before they sync, both versions are kept (rclone adds `.conflict` to one of the file names) and you merge them by hand. If rclone ever says it needs `--resync`, run the first-time command again.

## Features

- Folders and notes in the sidebar, right-click to rename, move or delete
- Tabs for open notes, unsaved dot, restored when you reopen the app
- Live Markdown styling: headings, **bold**, *italic*, ~~strike~~, `inline code`, links, lists, checklists, quotes
- Code blocks with Dracula colours for C, Rust, Python, Bash and JavaScript
- **Run code blocks**: a Run button on every C, Rust, Python, Bash and JS block, output in a panel at the bottom, with an input box for programs that read from stdin (like `fgets`)
- Network and database diagrams inside notes, editable inline or in their own window
- Search across titles and contents
- Autosave a moment after you stop typing, and saving on close
- Deleted notes go to `~/Notes/.trash`, so nothing is lost by accident
- Saves through a temp file and rename, so a crash never leaves a half-written note
- Names with `/`, `\` or a leading `.` are refused, so a title can't write outside the notes folder
- Dark mode by default, light mode with the sun button

## Running code

Run uses the compilers already on your computer: `cc` for C (gcc on CachyOS, clang on macOS), `rustc`, `python3`, `bash` and `node`. Install the ones you need:

```bash
sudo pacman -S gcc python nodejs      # CachyOS
xcode-select --install                # macOS: gives you cc
```

Each run happens in a fresh temp folder, compile errors show in red, and a program is stopped after 10 seconds (60 for compiling). Code only runs when you press Run, but it runs as you, with full access to your files, so don't press Run on code from someone you don't trust.

## Diagrams

Diagram blocks open inline in the note, so you see and edit the diagram instead of its text. Source switches a block back to plain text, and Pop out opens the diagram in its own window. The note file keeps the plain text block, so autosave, Git and Syncthing work as before. The Diagram menu in the toolbar inserts a new block.

A `network` block describes devices, links and IP addresses. Ping between devices to watch packets travel hop by hop, and a reply comes back.

```network
# comments start with #
device R1 router 260 60 ip=192.168.1.1/24
device SW1 switch 260 180
device PC1 pc 120 300 ip=192.168.1.10/24 label="My PC"
link R1 SW1
link SW1 PC1 label="Gi0/1"
```

A `db` block describes tables, columns and foreign keys. Relationships are drawn as crow's-foot lines, and Copy SQL gives you the matching CREATE TABLE statements.

```db
table users 40 40
  id int pk
  email varchar(255) unique
  team_id int null fk=teams.id
table teams 360 40
  id int pk
  name text
```

Editor controls:

- Drag a device or table to move it, and drag the background to pan
- Ctrl+scroll (⌘+scroll on macOS) to zoom, F to fit the diagram
- Delete removes the selection, Esc cancels the current action
- L is the link tool, P is the ping tool
- Source shows the block's text, Diagram switches back
- Pop out opens the same diagram in its own window, close it to bring the diagram back inline

## Links between notes

Write `[[Note title]]` to link to another note, `[[Folder/Note title]]` when two folders have a note with the same name, or `[[Note title|other text]]` to show different text. **Ctrl+click** a link (or put the cursor on it and press **Alt+Enter**) to open it. A link to a note that doesn't exist yet creates it.

Ctrl+Shift+K picks a note from a list and inserts the link. Under the title of each note, "Linked from" lists the notes that link to it. Renaming a note updates every link to it.

## Export, print and images

The Export menu in the toolbar (also in Ctrl+P):

- **PDF** (Ctrl+Shift+E): A4 pages with the same fonts, selectable text, diagrams as sharp vector drawings
- **Print**: makes the PDF and opens it in your PDF viewer, print from there
- **Word (.docx)**: headings use Word's heading styles, diagrams become images
- **Copy note as image** (Ctrl+Shift+I): the whole note as a PNG on the clipboard, ready to paste into a chat or document
- **Copy diagram as image**: the diagram the cursor is in. Every diagram also has a Copy image button.

PDF and Word files go to your Downloads folder. Change it in Settings (Ctrl+,).

## AI assistant

Press **Ctrl+L** (or the AI button in the toolbar) to open a chat on the right. The assistant sees the open note, what you selected and what is selected in a diagram. Ask it things like "build a network diagram of my home", "add a users table to the database diagram", "make the selection shorter" or "turn this into a checklist". It writes the changes straight into the note, and Undo under its answer puts the note back.

It runs on your own computer through any server with the OpenAI chat API. Nothing is sent anywhere else.

**LM Studio:** load a model, then start the server (Developer tab, or `lms server start`). In Inkpad open Settings (Ctrl+,), click **LM Studio** and **Load models**, and pick one.

**llama.cpp:** start `llama-server -m your-model.gguf --port 8080`, then click **llama.cpp** in Settings.

Ollama works the same way on port 11434. Bigger models follow the instructions better, but even small ones (Gemma 4 E4B, Qwen 3) build working diagrams. Thinking models show "Thinking…" until they start answering.

To check a model from the command line:

```bash
INKPAD_AI_URL=http://127.0.0.1:1234/v1 INKPAD_AI_MODEL=<model id> cargo test live_model -- --ignored --nocapture
```

## Updates

Inkpad checks GitHub for a newer release when it starts, at most twice a day. If there is one, a card in the sidebar links to the release page. Nothing is downloaded or installed automatically. Turn it off or check by hand under the gear icon.

## Releasing

1. Add an entry for the new version at the top of `CHANGELOG.md` and commit it.
2. Run `./scripts/release.sh X.Y.Z` (for example `./scripts/release.sh 0.2.0`).

The script bumps the version in `Cargo.toml`, runs the tests, commits, tags `vX.Y.Z` and pushes. GitHub Actions then builds Linux and macOS and publishes the release. Follow it with `gh run watch`. Installed copies see the new version the next time they check.

## Shortcuts

Ctrl on Linux, ⌘ on macOS. **Ctrl+P** opens the command palette: type a few letters of any action or note title, pick it with the arrow keys and press Enter. Everything in the app can be reached from there. F1 lists all shortcuts.

| Keys | Action |
|---|---|
| Ctrl+P | Command palette (actions and notes) |
| Ctrl+L | Open or focus the AI assistant, again to close it |
| Ctrl+Shift+L | New AI chat |
| Ctrl+S | Save |
| Ctrl+N / Ctrl+Shift+N | New note / new folder |
| Ctrl+W | Close tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Alt+1 … 9 | Go to tab 1 to 9 |
| F2 | Rename the note |
| Ctrl+Shift+F | Search notes (Enter opens the first result) |
| Ctrl+\\ | Show or hide the sidebar |
| Ctrl+, | Settings |
| Ctrl+Shift+D | Light or dark |
| Ctrl+B / I / E | Bold / italic / inline code |
| Ctrl+K | Link |
| Ctrl+Shift+K | Link to another note |
| Ctrl+click / Alt+Enter | Open the note link |
| Ctrl+Shift+E | Export as PDF |
| Ctrl+Shift+I | Copy note as image |
| Ctrl+Shift+C | Code block (language picked next to the button) |
| Ctrl+Enter | Toggle checkbox on the current line |
| Ctrl+R | Run the code block the cursor is in |
| Ctrl+Shift+O | Show or hide the output panel |
| Ctrl+1 / 2 / 3 / 0 | Heading 1 / 2 / 3 / normal text |
| Esc | Back to the note from search or chat |
| F1 | Show shortcuts |

## Code layout

| File | What it does |
|---|---|
| `src/store.rs` | Everything on disk: folders, notes, safe names, trash, search |
| `src/markdown.rs` | Turns Markdown into styled text, plus the code highlighter |
| `src/runner.rs` | Compiles and runs code blocks in the background, with time limits |
| `src/config.rs` | Per-computer settings: notes folder, open tabs, update switch |
| `src/update.rs` | Checks GitHub for a newer release |
| `src/ai.rs` | Talks to the local AI server, streams answers |
| `src/chat.rs` | The AI panel, what the model sees and how its changes are applied |
| `src/links.rs` | `[[note links]]`: finding, resolving, renaming |
| `src/export/` | PDF, Word and PNG export: Markdown to blocks, page layout, diagram drawing, writers |
| `src/theme.rs` | Colours, fonts and the custom widgets (rows, tabs, icons) |
| `src/diagram/network.rs` | Network editor, text format, routing and packet animation |
| `src/diagram/db.rs` | Database editor, text format, SQL export |
| `src/diagram/canvas.rs` | Shared pan and zoom, grid and colours |
| `src/main.rs` | The window: sidebar, tabs, toolbar, editor, dialogs, shortcuts |

Run the tests with `cargo test`.

Built with [egui](https://github.com/emilk/egui). Fonts: Inter and JetBrains Mono, both under the SIL Open Font License (see `assets/`).

MIT licensed, see `LICENSE`. Built with help from Claude (Anthropic).
