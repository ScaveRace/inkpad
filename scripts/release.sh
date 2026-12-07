#!/usr/bin/env bash
# Usage: ./scripts/release.sh 0.2.0
# Bumps the version, runs the tests, commits, tags and pushes.
# GitHub Actions then builds the Linux and macOS files and publishes the release.
set -euo pipefail

new="${1:?usage: ./scripts/release.sh <version>, e.g. 0.2.0}"
if [[ ! "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Version must look like 1.2.3"; exit 1
fi
if [[ -n "$(git status --porcelain)" ]]; then
  echo "Commit or stash your changes first."; exit 1
fi

# perl works the same on macOS and Linux (sed doesn't). Replaces only the first version line.
perl -0pi -e "s/^version = \"[^\"]*\"/version = \"$new\"/m" Cargo.toml
cargo test --quiet
git add Cargo.toml Cargo.lock
git commit -m "Release v$new"
git tag "v$new"
git push origin HEAD "v$new"
echo "Pushed v$new. Watch the build with: gh run watch"
