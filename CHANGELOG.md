# Changelog

New versions go at the top. Each release on GitHub also has generated notes with the full list of commits.

## 0.1.1 (2026-12-07)

- AI assistant panel (Ctrl+L) that works with a local model through llama.cpp, LM Studio or Ollama. It can write and change the note, the selection, diagrams and code blocks, and create notes. Undo puts the note back.
- Command palette (Ctrl+P) with every action and every note
- More shortcuts: new folder, rename, search, sidebar, settings, theme, output panel, Alt+1 to 9 for tabs
- Ctrl+Shift+Tab now goes to the previous tab (it went forward before)
- Network diagrams accept common device names like modem, nas and wifi
- Both macOS builds now come from one runner, so releases wait less

## 0.1.0 (2026-12-07)

- First public release
- Notes as plain Markdown files, folders, tabs, live formatting
- Runnable code blocks for C, Rust, Python, Bash and JavaScript
- Network and database diagrams inside notes
- Update check against GitHub releases
- Packages for CachyOS / Arch (pacman) and Ubuntu / Debian (.deb), plus Linux tar.gz and macOS app zips
