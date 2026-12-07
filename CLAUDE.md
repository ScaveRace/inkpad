# Inkpad: notes for Claude Code

Read `docs/PROJECT.md` first: it explains what the app does, where data lives, the cloud plan and the release flow.

## Stack
- Rust 2024 edition, eframe/egui **0.37** (newer than most training data). When unsure about an API, grep the real source in `~/.cargo/registry/src/*/egui-0.37*/src`. Known differences: `eframe::App::ui(&mut self, ui, frame)` instead of `update`, panels are `egui::Panel::left/top/bottom(id).show(ui, ..)`, `egui::Frame::NONE`, `CornerRadius::same(u8)`, `rect_stroke(.., StrokeKind::Inside)`, `ui.close()` for menus, `LayoutSection.byte_range` uses `ByteIndex`, text cursor indices are wrappers (`.0`), `Id::new` is deprecated.
- No async runtime. Background work (code runner, update check) uses threads and `Arc<Mutex<..>>`.
- `ureq` + `serde_json` for the update check and the AI chat (`src/ai.rs`, OpenAI chat API with streaming).
- egui ignores Shift when a shortcut pattern lacks it, so check every Ctrl+Shift+X before its Ctrl+X (see `App::shortcuts`).
- New actions go into `Cmd` and `commands()` in `main.rs` so they show up in the command palette and the F1 list.

## Rules
- Notes are plain Markdown. Never store app state inside the notes folder (it gets synced). Per-computer state goes through `src/config.rs`.
- The editor's `LayoutJob` must contain every byte of the note text, in order (the TextEdit relies on it). There is a test for this in `markdown.rs`, keep it passing.
- Anything built from a note title or folder name goes through `store::safe_name` / the `Store` methods (path traversal protection).
- Dark mode is the default. Black and white UI, Dracula colours only for code and diagram accents. Icons are drawn with shapes, not emoji or icon fonts.
- `cargo build` must have zero warnings and `cargo test` must pass before any commit.
- Docs and README: short, plain sentences, no marketing words, and no semicolons in prose (the owner dislikes them).

## Releasing
- Set `update::REPO` in `src/update.rs` to `owner/repo` once the GitHub repo exists.
- `./scripts/release.sh X.Y.Z` bumps the version, tests, commits, tags `vX.Y.Z` and pushes. `.github/workflows/release.yml` builds Linux and macOS and publishes the release. The tag must equal the Cargo.toml version (the workflow checks).

## Testing the UI headless
`xvfb-run -s "-screen 0 1400x1000x24" bash -c 'LIBGL_ALWAYS_SOFTWARE=1 INKPAD_DIR=/tmp/inktest ./target/debug/inkpad & sleep 6; import -window root /tmp/shot.png; kill %1'` takes a screenshot without a real display (needs xvfb and imagemagick). `INKPAD_DIR` overrides the notes folder.
