# Releasing CC Switch

Releases are built and published by `.github/workflows/release.yml` when a
tag matching `v*` is pushed. The workflow first runs the full CI suite, then
builds every platform, publishes the GitHub Release, and finally uploads the
updater manifest `latest.json` to that release.

## Stable vs. pre-release tags

The tag name decides the release channel:

| Tag                         | GitHub release        | Marked "latest" | Offered by the in-app updater |
| --------------------------- | --------------------- | --------------- | ----------------------------- |
| `v4.1.0`                    | regular release       | yes             | yes, immediately              |
| `v4.1.0-beta.1`, `-rc.1`, … | pre-release           | no              | no                            |

Rule: **any tag containing `-` is a pre-release**; every other tag is a stable
release (`prerelease: ${{ contains(github.ref_name, '-') }}`).

The updater endpoint in `src-tauri/tauri.conf.json` is
`https://github.com/<repo>/releases/latest/download/latest.json`. GitHub's
`/releases/latest` skips pre-releases, so:

- a stable tag becomes the latest release and its `latest.json` is served to
  every client without any manual step;
- a pre-release never replaces the stable `latest.json`; users are not offered
  it until a stable tag is pushed.

For stable tags the `assemble-latest-json` job verifies after upload that
`/releases/latest` points at the new tag, that the release is not marked as a
pre-release, and that `/releases/latest/download/latest.json` serves the new
version. The job fails otherwise.

Do not promote or demote releases by hand in the GitHub UI; push a new tag
instead. (Opt-in beta channels for the updater are tracked separately.)

## Checklist

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`; update `CHANGELOG.md`.
2. Merge to `main` and wait for CI to pass.
3. Tag and push: `git tag v4.1.0 && git push origin v4.1.0`
   (or `v4.1.0-beta.1` for a pre-release).
4. Check the `Release` workflow run, including the `Verify stable release is
   served by /releases/latest` step for stable tags.
