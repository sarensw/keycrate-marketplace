#!/usr/bin/env python3
"""Builds every extension in extensions/ from its source, checks its manifest, and writes the registry KeyCrate reads:
site/index.json plus one zip per extension. Each plugin.wasm also lands next to its manifest, for `keycrate check`.

    python3 scripts/build.py [base URL of the published site]

Needs Rust with the wasm32-wasip1 target (`rustup target add wasm32-wasip1`) for Cargo.toml folders, Go for go.mod ones.
"""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASE = (sys.argv[1] if len(sys.argv) > 1 else "https://sarensw.github.io/keycrate-marketplace").rstrip("/")
SITE = os.path.join(ROOT, "site")
MAX_SIZE = 10 << 20  # KeyCrate runs every extension in its own process: keep them small


def manifest_problems(folder, m):
    problems = []
    if m.get("id") != folder:
        problems.append(f"the folder must be named like the manifest's id ({m.get('id')})")
    if not re.fullmatch(r"[a-z0-9-]+(\.[a-z0-9-]+)+", m.get("id", "")):
        problems.append("id must be reverse-DNS in lowercase, like com.example.battery")
    if not re.fullmatch(r"\d+\.\d+\.\d+", m.get("version", "")):
        problems.append("version must look like 1.2.3")
    for key in ("name", "description", "actions"):
        if not m.get(key):
            problems.append(f"{key} is missing")
    actions = m.get("actions") or []
    if len({a.get("id") for a in actions}) != len(actions) or not all(a.get("id") and a.get("name") for a in actions):
        problems.append("every action needs its own id and a name")
    for setting in (s for a in actions for s in a.get("settings") or []):
        if not setting.get("key") or not setting.get("title") or setting.get("type") not in (None, "app", "emoji", "input", "volume"):
            problems.append(f"setting {setting}: needs key and title; type is app, emoji, input, volume or left out")
    for action in actions:
        if "color" in action and not re.fullmatch(r"#[0-9A-Fa-f]{6}", str(action["color"])):
            problems.append(f"action {action.get('id')}: color should look like #1E7F3B")
    for host in m.get("network") or []:
        if not re.fullmatch(r"local|(\*\.)?[a-z0-9-]+(\.[a-z0-9-]+)+", host):
            problems.append(f'network: "{host}" should be a host like api.example.com, *.example.com or local')
    return problems


def build(src):
    """Compiles the source in `src` to WebAssembly and returns the path of the module."""
    if os.path.exists(os.path.join(src, "Cargo.toml")):
        with open(os.path.join(src, "Cargo.toml"), "rb") as f:
            name = tomllib.load(f)["package"]["name"]
        target = os.path.join(ROOT, "target")  # one cache for all of them
        subprocess.run(["cargo", "build", "--quiet", "--release", "--locked", "--target", "wasm32-wasip1",
                        "--manifest-path", os.path.join(src, "Cargo.toml"), "--target-dir", target], check=True)
        return os.path.join(target, "wasm32-wasip1", "release", f"{name}.wasm")
    if os.path.exists(os.path.join(src, "go.mod")):
        out = os.path.join(ROOT, "target", "go", os.path.basename(src) + ".wasm")
        subprocess.run(["go", "build", "-trimpath", "-o", out, "."], cwd=src, check=True,
                       env=os.environ | {"GOOS": "wasip1", "GOARCH": "wasm"})
        return out
    raise ValueError("no source to build: add Cargo.toml (Rust) or go.mod (Go)")


def package(folder, manifest_path, module, zip_path):
    """The zip KeyCrate installs: <id>/manifest.json and <id>/plugin.wasm. Fixed dates, so the same build has the same hash."""
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, path in (("manifest.json", manifest_path), ("plugin.wasm", module)):
            info = zipfile.ZipInfo(f"{folder}/{name}", date_time=(1980, 1, 1, 0, 0, 0))
            info.external_attr = 0o644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            with open(path, "rb") as f:
                z.writestr(info, f.read())


def main():
    shutil.rmtree(SITE, ignore_errors=True)
    os.makedirs(SITE)
    entries, failed = [], []
    for folder in sorted(os.listdir(os.path.join(ROOT, "extensions"))):
        src = os.path.join(ROOT, "extensions", folder)
        if not os.path.isdir(src):
            continue
        try:
            manifest_path = os.path.join(src, "manifest.json")
            with open(manifest_path) as f:
                m = json.load(f)
            problems = manifest_problems(folder, m)
            if problems:
                raise ValueError("; ".join(problems))
            module = build(src)
            with open(module, "rb") as f:
                wasm = f.read()
            if not wasm.startswith(b"\0asm") or len(wasm) > MAX_SIZE:
                raise ValueError(f"plugin.wasm must be a WebAssembly module of at most {MAX_SIZE >> 20} MB")
            shutil.copyfile(module, os.path.join(src, "plugin.wasm"))
            zip_name = f"{m['id']}-{m['version']}.zip"
            package(folder, manifest_path, module, os.path.join(SITE, zip_name))
            with open(os.path.join(SITE, zip_name), "rb") as f:
                sha = hashlib.sha256(f.read()).hexdigest()
            entries.append({key: m[key] for key in ("id", "name", "version", "author", "description") if key in m} | {
                "symbol": m["actions"][0].get("symbol"),
                "network": m.get("network", []),
                "download": f"{BASE}/{zip_name}",
                "sha256": sha,
            })
            print(f"ok    {folder} {m['version']}, plugin.wasm {len(wasm) >> 10} KB")
        except (ValueError, KeyError, json.JSONDecodeError, subprocess.CalledProcessError) as error:
            failed.append(folder)
            print(f"error {folder}: {error}")
    with open(os.path.join(SITE, "index.json"), "w") as f:
        json.dump({"extensions": entries}, f, indent=2, ensure_ascii=False)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
