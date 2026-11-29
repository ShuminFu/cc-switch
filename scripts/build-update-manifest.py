#!/usr/bin/env python3
"""Build the Tauri updater manifest for a release (FEAT-17).

Reads `*.sig` files from the downloaded release assets, maps them to updater
platforms and embeds release notes from docs/release-notes/<tag>-<lang>.md:
`notes` holds the English text and `notes_i18n` every available language,
which the app uses to show notes in the user's locale.
"""
import argparse
import datetime
import json
import pathlib

PLATFORM_PATTERNS = [
    # (suffix, platform keys)
    (".tar.gz", ["darwin-aarch64", "darwin-x86_64"]),  # universal macOS bundle
    ("-Windows-arm64.msi", ["windows-aarch64"]),
    ("-Windows.msi", ["windows-x86_64"]),
    ("-Linux-arm64.AppImage", ["linux-aarch64"]),
    ("-Linux-x86_64.AppImage", ["linux-x86_64"]),
]
LANGS = ["en", "zh", "ja", "de"]


def platforms(assets: pathlib.Path, base_url: str) -> dict:
    out = {}
    for sig in sorted(assets.glob("*.sig")):
        name = sig.name[: -len(".sig")]
        for suffix, keys in PLATFORM_PATTERNS:
            if name.lower().endswith(suffix.lower()):
                entry = {
                    "signature": sig.read_text().strip(),
                    "url": f"{base_url}/{name}",
                }
                for key in keys:
                    out[key] = entry
                break
    return out


def notes(notes_dir: pathlib.Path, tag: str) -> dict:
    found = {}
    for lang in LANGS:
        path = notes_dir / f"{tag}-{lang}.md"
        if path.is_file():
            text = path.read_text(encoding="utf-8").strip()
            if text:
                found[lang] = text
    return found


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--tag", required=True)
    ap.add_argument("--assets", required=True, type=pathlib.Path)
    ap.add_argument("--notes-dir", required=True, type=pathlib.Path)
    ap.add_argument("--out", required=True, type=pathlib.Path)
    args = ap.parse_args()

    base_url = f"https://github.com/{args.repo}/releases/download/{args.tag}"
    i18n = notes(args.notes_dir, args.tag)
    manifest = {
        "version": args.tag.removeprefix("v"),
        "notes": i18n.get("en", f"Release {args.tag}"),
        "notes_i18n": i18n,
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime(
            "%Y-%m-%dT%H:%M:%SZ"
        ),
        "platforms": platforms(args.assets, base_url),
    }
    if not manifest["platforms"]:
        raise SystemExit("no signed updater artifacts found")
    args.out.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")


if __name__ == "__main__":
    main()
