# AGENTS.md

This repository is KeyCrate's extension marketplace. Each folder in `extensions/` is one extension. CI builds it from source to WebAssembly and publishes it.

## Before writing or changing an extension

Read the extension guide. It is the protocol and the rules; follow it exactly:
- `keycrate guide`, if KeyCrate is installed (`/Applications/KeyCrate.app/Contents/MacOS/KeyCrate guide`), or
- https://raw.githubusercontent.com/sarensw/KeyCrate/main/.claude/skills/keycrate-extension/SKILL.md

`extensions/app.keycrate.hue` is a complete example: pairing, a key saved in `/data`, several requests at once.

## Rules for this repository

- One folder per extension, named exactly like the manifest's `id`: `extensions/com.example.battery/`.
- Source only: Rust with `Cargo.toml` and `Cargo.lock`, or Go with `go.mod`. Never commit `plugin.wasm` or `target/`.
- List every host the extension talks to under `network`, and nothing more.
- Raise `version` in manifest.json with every change.
- `python3 scripts/build.py` builds and checks everything the way CI does, and puts each `plugin.wasm` next to its manifest. Then `keycrate check extensions/<id>` runs one the way the deck does. Both must pass before a pull request. Pressing in `keycrate check` really happens (lights switch), so ask the user before `--press`.
