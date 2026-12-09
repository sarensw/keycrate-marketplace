# KeyCrate Marketplace

Extensions for [KeyCrate](https://github.com/sarensw/KeyCrate), the deck shaped like your keyboard. KeyCrate shows them under **Settings → Extensions → Browse**. Before it installs one that connects to anything, it asks you.

| Extension | What it does | Connects to |
|---|---|---|
| [Philips Hue](extensions/app.keycrate.hue) | Switch rooms, zones and lights, recall scenes | your local network, discovery.meethue.com |

## Make one

An extension is a small WebAssembly program. KeyCrate sends it events as JSON lines (a key appeared, a key was pressed, a tick every second), and it answers with JSON lines: a title, an SF Symbol, a meter, or a request. It can reach the network only through KeyCrate, and only the hosts its manifest lists. Write it in any language that compiles to `wasm32-wasip1`; Rust and Go build here.

[The guide](https://github.com/sarensw/KeyCrate/blob/main/.claude/skills/keycrate-extension/SKILL.md) has the protocol, the manifest, templates in Rust and Go, and how to test. Your AI assistant can use it:
- **Claude Code, Codex and others, in this repository:** [AGENTS.md](AGENTS.md) tells them how. Ask: "make a KeyCrate extension that shows my battery".
- **Any AI chat:** "Read https://raw.githubusercontent.com/sarensw/KeyCrate/main/.claude/skills/keycrate-extension/SKILL.md, then write a KeyCrate extension that …"
- **With KeyCrate installed:** `keycrate guide` prints the guide. `keycrate` is the app's own binary: `/Applications/KeyCrate.app/Contents/MacOS/KeyCrate`.

## Try it

```sh
python3 scripts/build.py                     # builds every extension, as the marketplace does
keycrate check extensions/<id> --press <action>
```

`keycrate check` runs the extension the way the deck does and says what's wrong. To use it before it's published, copy `manifest.json` and `plugin.wasm` to `~/.config/keycrate/extensions/<id>/`.

## Submit

1. Add `extensions/<id>/` with `manifest.json` and the source: Rust (`Cargo.toml` and `Cargo.lock`) or Go (`go.mod`). Name the folder exactly like the manifest's `id`. Don't commit `plugin.wasm`: the marketplace builds it from the source.
2. Open a pull request. CI builds it and checks the manifest. A maintainer reads the source, especially what it sends where.
3. Once it's merged, it shows up in KeyCrate within minutes.

An update is a pull request that raises `version`.

## How it's published

On every push to `main`, GitHub Actions runs `scripts/build.py` and publishes `index.json` with one zip per extension on GitHub Pages: <https://sarensw.github.io/keycrate-marketplace/index.json>. KeyCrate downloads over HTTPS and checks each zip against its SHA-256 in `index.json`. Inside KeyCrate, an extension can't see your files, and can connect only to what its manifest lists. You agree to that list before installing.
