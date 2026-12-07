# Prompt to give Claude Code

Unzip Inkpad, open a terminal in the `inkpad` folder, run `claude`, and paste everything below the line.

Before you start, have the GitHub CLI installed and logged in: `gh auth login` (CachyOS: `sudo pacman -S github-cli`, macOS: `brew install gh`).

---

This folder is Inkpad, my local Markdown notes app in Rust (egui 0.37). Read `CLAUDE.md` and `docs/PROJECT.md` first.

I want to publish it on GitHub so I can share it and release new versions, and so installed copies tell users when an update is out. Please:

1. Ask me (all at once, before changing anything): my GitHub username, the repo name (default `inkpad`), public or private, and the name to put in `LICENSE`.
2. Run `cargo build` and `cargo test` and fix anything that fails. Zero warnings.
3. Fill in my name in `LICENSE`, and set `REPO` in `src/update.rs` to `<username>/<repo>`. Update README.md: add a short "Download" section at the top pointing to the GitHub Releases page (Linux tar.gz, macOS .app zip, and the right-click → Open note for the unsigned macOS app), and replace any placeholder links. Keep the README's plain style and don't use semicolons in prose.
4. Make sure `.gitignore` covers `target/` and OS junk, then `git init`, commit everything with a clear first commit message, and create the repo with `gh repo create <repo> --<public|private> --source=. --push`.
5. Check that the CI workflow passes on GitHub (`gh run watch`). If it fails, read the logs, fix the cause, commit and push again.
6. Make the first release with `./scripts/release.sh 0.1.0` (the version is already 0.1.0, so if the script refuses because nothing changed, tag `v0.1.0` and push the tag instead). Watch the Release workflow. Confirm the release has three files: Linux x86_64 tar.gz, macOS Apple Silicon zip and macOS Intel zip. Fix the workflow if anything is missing.
7. Test the update check for real: tell me how to run the 0.1.0 build, then bump to 0.1.1 with a tiny harmless change (for example a CHANGELOG.md entry), release it, and confirm that the 0.1.0 build shows the "Inkpad 0.1.1 is available" card (Settings → Check now forces a check).
8. Add a `CHANGELOG.md` and a short "Releasing" section to the README explaining `./scripts/release.sh X.Y.Z`.
9. Finish with a short summary: the repo URL, the release URL, and the exact steps for my next release.

Ask before anything irreversible (deleting tags or releases, force-pushing, making the repo public if I said private).
