# Supply-chain checks

CI's `Supply Chain (licenses, advisories)` job (`.github/workflows/ci.yml`, job
`supply-chain`) runs three checks:

| Step                                   | Blocking         | What it checks                                           |
| -------------------------------------- | ---------------- | -------------------------------------------------------- |
| `cargo-deny (licenses, bans, sources)` | yes              | `src-tauri/deny.toml`: license allow list, crate sources |
| `cargo-deny (RustSec advisories)`      | no (report-only) | RustSec advisories for the locked Rust graph             |
| `pnpm audit (production dependencies)` | yes, at `high`   | npm advisories for production dependencies               |

The advisory and audit steps run with `if: ${{ !cancelled() }}`, so they still
report when the license step fails (CCS-012).

Run them locally:

```bash
cargo deny --manifest-path src-tauri/Cargo.toml check bans licenses sources
cargo deny --manifest-path src-tauri/Cargo.toml check advisories
pnpm audit --prod --audit-level=high
```

## Decisions

### zip without default codecs (CCS-012)

`zip` is built with `default-features = false, features = ["deflate", "deflate64"]`.

- What we write: WebDAV sync archives use `CompressionMethod::Deflated` only
  (`src-tauri/src/services/webdav_sync/archive.rs`).
- What we read: skill ZIPs (GitHub zipballs and user-selected local ZIPs) are
  Deflate. Deflate64 is kept because Windows Explorer writes it for large
  archives. GitHub never produces bzip2, LZMA, XZ, zstd or PPMd zips.
- Why: the default codecs pulled `libbz2-rs-sys`, licensed `bzip2-1.0.6`, which
  is not on the allow list, plus the C `zstd` and `lzma` sources. Dropping them
  keeps the license check green and shrinks the binary.
- Effect: a skill ZIP that uses another codec fails to import with an error.
  Nothing is left on disk. The test
  `extract_local_zip_reads_deflate_and_rejects_codecs_that_are_not_built_in`
  in `src-tauri/src/services/skill.rs` covers this.
- To revisit: record the need here first, then add the codec feature and its
  license to `deny.toml` in the same change.

### License allow list

Only licenses that a crate in the graph actually uses are listed. Unused
entries (formerly `OpenSSL` and `Unicode-DFS-2016`) only produce
`license-not-encountered` warnings and hide real changes.
`tests/scripts/ciWorkflow.test.ts` guards both points.

### Advisories stay report-only

The RustSec step is report-only until the open advisories are triaged. As of
the CCS-012 change, most open advisories have a semver-compatible fix
(`cargo update -p <crate>`). The rest are unmaintained crates with no fix,
pulled in by Tauri and GTK. Remove `continue-on-error` from the step once
`cargo deny check advisories` is clean or every remaining entry has an
`ignore` with a reason.
