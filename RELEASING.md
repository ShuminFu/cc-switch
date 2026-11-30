# Releasing CC Switch

Releases are built and published by `.github/workflows/release.yml` when a
tag matching `v*` is pushed. The workflow first runs the full CI suite, then
builds every platform, publishes the GitHub Release, and finally publishes the
updater manifests.

## Stable vs. pre-release tags

The tag name decides the release channel:

| Tag                         | GitHub release        | Marked "latest" | Stable channel | Beta channel |
| --------------------------- | --------------------- | --------------- | -------------- | ------------ |
| `v4.1.0`                    | regular release       | yes             | yes            | yes          |
| `v4.1.0-beta.1`, `-rc.1`, … | pre-release           | no              | no             | yes          |

Rule: **any tag containing `-` is a pre-release**; every other tag is a stable
release (`prerelease: ${{ contains(github.ref_name, '-') }}`).

Do not promote or demote releases by hand in the GitHub UI; push a new tag
instead.

## Update channels (CCS-801)

Users pick **Stable** or **Beta** in Settings → About (stored as
`updateChannel` in `settings.json`, default stable). The backend
(`src-tauri/src/update_channel.rs`) builds every updater — the check, the
download and the "is an update available" probe of the recovery screen — with
the endpoints of that channel:

| Channel | Endpoints, in order                                                                                                            |
| ------- | ------------------------------------------------------------------------------------------------------------------------------ |
| stable  | `releases/download/updater/latest.json`, then `releases/latest/download/latest.json`                                           |
| beta    | `releases/download/updater/beta.json`, then `releases/download/updater/latest.json`                                            |

The `updater` release is a permanent pre-release that only holds the channel
manifests; the workflow creates it on first use. **Do not delete it.** Its
assets are written by the `Publish updater manifests` job
(`scripts/updater-manifest.mjs`):

- `latest.json` — replaced by a stable tag that is newer than the one it
  serves;
- `beta.json` — replaced by any tag (stable or pre-release) that is newer than
  the one it serves, so beta users also move onto the final release;
- neither manifest ever moves backwards, so a hotfix on an older line does not
  hide a newer release.

Each tag's own release also gets its `latest.json`, which keeps the
pre-channel endpoint (`/releases/latest/download/latest.json`, used by
clients older than CCS-801 and as the stable fallback) working.

On the client the stable channel additionally refuses any version with a
pre-release suffix, even if one ends up in a stable manifest.

The job verifies that every manifest it published is served at its fixed URL,
that the stable manifest never serves a pre-release, and, for stable tags,
that `/releases/latest` points at the new tag, is not marked as a pre-release
and serves the new `latest.json`. The job fails otherwise.

To pull a bad beta, push a newer tag (for example `-beta.2`); to roll a
channel back by hand, re-upload an older manifest to the `updater` release
with `gh release upload updater latest.json --clobber`.

## Checklist

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`; update `CHANGELOG.md`.
2. Merge to `main` and wait for CI to pass.
3. Tag and push: `git tag v4.1.0 && git push origin v4.1.0`
   (or `v4.1.0-beta.1` for a pre-release).
4. Check the `Release` workflow run, including the `Verify the channel
   endpoints serve this release` step and, for stable tags, `Verify stable
   release is served by /releases/latest`.
