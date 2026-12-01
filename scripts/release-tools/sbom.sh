#!/usr/bin/env bash
# REL-03: CycloneDX SBOMs for a release.
#
#   scripts/release-tools/sbom.sh <tag> <out-dir>
#
# Writes <out-dir>/cc-switch-<tag>-cargo.cdx.json (every crate in the shipped
# binary, all targets, without build-only dependencies) and
# <out-dir>/cc-switch-<tag>-npm.cdx.json (the production npm tree). Needs
# `pnpm install` to have run; installs cargo-cyclonedx if it is missing.
set -euo pipefail

tag="${1:?usage: sbom.sh <tag> <out-dir>}"
out="${2:?usage: sbom.sh <tag> <out-dir>}"
CARGO_CYCLONEDX_VERSION="0.5.10"

root="$(cd "$(dirname "$0")/../.." && pwd)"
mkdir -p "$out"
out="$(cd "$out" && pwd)"

if ! cargo cyclonedx --version >/dev/null 2>&1; then
  cargo install cargo-cyclonedx --locked --version "$CARGO_CYCLONEDX_VERSION"
fi

name="cc-switch-${tag}-cargo.cdx"
cargo cyclonedx --manifest-path "$root/src-tauri/Cargo.toml" \
  --format json --spec-version 1.5 --no-build-deps \
  --override-filename "$name"
mv "$root/src-tauri/$name.json" "$out/$name.json"

node "$root/scripts/release-tools/npm-sbom.mjs" --out "$out/cc-switch-${tag}-npm.cdx.json"

for f in "$out"/*.cdx.json; do
  node -e '
    const bom = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
    if (bom.bomFormat !== "CycloneDX" || !(bom.components || []).length) {
      console.error(`${process.argv[1]}: not a CycloneDX BOM with components`);
      process.exit(1);
    }
    console.log(`${process.argv[1]}: CycloneDX ${bom.specVersion}, ${bom.components.length} components`);
  ' "$f"
done
