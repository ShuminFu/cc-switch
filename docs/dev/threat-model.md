# Threat model (SR-02)

STRIDE review of the parts of CC Switch that accept input from outside the user's own UI. Each row lists the threat, the current mitigation and what is left (residual risk). Review this file when one of these surfaces changes.

**Assets:** provider API keys and OAuth tokens (keychain, live CLI configs), the user's spending (requests made with their keys), the CLIs' live config files, the database (`cc-switch.db`), sync payloads.

**Trust boundaries:** web pages / other apps → OS URL handler → `ccswitch://` parser; LAN clients → local proxy; local processes → proxy on loopback and single-instance socket; remote storage (WebDAV/S3/git) → sync import; catalog / team bundle servers → app; user-provided scripts → QuickJS sandbox.

## Local proxy (`proxy/`)

| | Threat | Mitigation | Residual |
|---|---|---|---|
| S | A LAN host uses the user's keys through the proxy | Loopback by default; on a non-loopback address every remote request must present the per-install access token (`proxy/access.rs`, SEC-05/08). The token is stored in the keychain (SR-01) | Any **local** process can use the proxy on loopback (same as reading the live config files) |
| T | A malicious upstream response corrupts the client stream | SSE splitter bounds events at 32 MB (`proxy/sse.rs`), buffered responses at 64 MB; transforms are fuzzed (`fuzz/`: `sse`) | Semantic tampering by a hostile upstream is out of scope (the user chose the provider) |
| R | Requests cannot be attributed | Request log with provider, model, status and cost per request (usage DB) | Log is local and editable by the user |
| I | Keys or prompts leak into logs | Headers/bodies are only logged through `proxy::redact`; body capture (PX-02) is opt-in and redacted | Captured bodies contain prompts by design |
| D | Oversized / never-ending upstream or client bodies exhaust memory | Size limits above; per-provider concurrency limits (PX-08); circuit breaker | No global request rate limit for loopback clients |
| E | Request hooks (PX-10) read credentials or reach the network | Hooks run in QuickJS with 32 MB / 10 s limits, no network or FS; credential headers are hidden and immutable | A hook can still change the request body/model (by design) |

## Deep links (`deeplink/`)

| | Threat | Mitigation | Residual |
|---|---|---|---|
| S | Any web page opens a link that adds a provider pointing at an attacker's endpoint | Nothing is applied without the confirmation dialog; SR-03 signed links show a "verified" badge, unsigned / unknown-key links a warning | Users can still confirm an unsigned link |
| T | A signed team link is edited in transit (endpoint, key) | `sig` covers every parameter (canonical message); a changed link is rejected with `deeplink.signature_invalid` | Keys are only as trustworthy as `trustedDeeplinkKeys` / team subscriptions |
| I | `configUrl` fetch leaks data or reaches internal hosts | Remote config URLs are validated (https, no private/loopback targets, `deeplink/utils.rs`) | – |
| D | Malformed links crash the parser | Parser fuzzed (`fuzz/`: `deeplink`); errors become `deeplink-error` events | – |
| E | A link activates a project or imports skills silently | Profile activation and skill/MCP imports go through the same dialog | – |

## Single-instance socket

The second launch forwards its arguments (including `ccswitch://` URLs) to the running instance (`tauri-plugin-single-instance`; a Unix socket under `/tmp` on macOS, a named pipe / D-Bus elsewhere).

| | Threat | Mitigation | Residual |
|---|---|---|---|
| S/T | A local process injects arguments | Only `ccswitch://` URLs are acted on, and they go through the deep-link parser + confirmation dialog like any other link | Local processes running as the user are trusted (they can read the config anyway) |
| D | Flooding the socket | Each message is parsed independently; bad URLs are dropped | – |

## Sync (WebDAV / S3 / git export, TS-01..07)

| | Threat | Mitigation | Residual |
|---|---|---|---|
| S | Someone with write access to the remote replaces the payload | Optional end-to-end encryption with a passphrase (FEAT-07, authenticated ChaCha20-Poly1305): a foreign payload fails to decrypt | Without a passphrase the remote is trusted |
| T | Conflicting or malicious records overwrite local data | Conflict-aware merge (TS-02) shows conflicts; snapshots before import; DB backups | – |
| I | Remote storage operator reads keys | E2E encryption; exports can omit secrets | Unencrypted sync stores keys in plaintext remotely |
| D | Huge or corrupt payloads | Import validates the SQL export header and runs in a transaction; SR-05 integrity check + recovery | – |

## Catalog and team bundles (FEAT-08, TS-03)

| | Threat | Mitigation | Residual |
|---|---|---|---|
| S/T | A mirror or MITM serves a modified catalog / bundle | minisign signatures verified against the built-in updater key (catalog) or the subscription's public key (bundles) before parsing | A compromised signing key |
| I | Bundles carry secrets | Bundles reference `requiredSecrets`; values are entered locally and go to the keychain | – |
| D | Malformed documents | Strict parsing with format checks; failures keep the previous catalog | – |

## Local data at rest

| | Threat | Mitigation | Residual |
|---|---|---|---|
| I | Another local user / backup tool reads keys from `cc-switch.db`, `settings.json`, OAuth token files | Keychain storage for every CC Switch-owned secret (FEAT-06, SR-01; fixture scan test); new files are `0600` | Live CLI configs must hold plaintext for the CLIs |
| T | Partial writes leave mixed configs | Atomic writes; multi-file switches staged with rollback (SR-06) | – |
| D | Corrupted database | Background `quick_check` with restore/export/start-fresh (SR-05) | – |
| I | Crash reports leak paths/keys | Reports are redacted; upload is opt-in, previewed, to a user-set endpoint only (SR-04) | – |

## Child processes (SR-07)

Test runs of MCP servers (PL-12) use `process_util::isolated`: allowlisted environment (no provider keys), private temp cwd, own process group / job object, whole-tree kill on timeout.

## Fuzzing

`src-tauri/fuzz/` holds cargo-fuzz targets that call `cc_switch_lib::fuzz_api` (feature `fuzzing`). `.github/workflows/fuzz.yml` runs each for 10 minutes nightly and uploads crashing inputs. The same entry points run on stable in `cargo test` (`fuzz_api::tests`, a seeded mutation smoke test), so regressions in the fuzzed code show up in normal CI too.

| Target | Untrusted input | Invariant checked (besides "no panic") |
|---|---|---|
| `sse` | upstream SSE stream, arbitrary chunking | – |
| `deeplink` | `ccswitch://` links incl. signatures | – |
| `config_merge` | provider config JSON / TOML merge | – |
| `local_api` (QA-03) | JSON-RPC lines on the local API socket (`local_api::server::handle`, in-memory DB, throwaway HOME, `proxy.start` dropped) | every response line is JSON-RPC 2.0; no `result` before `auth` |
| `plugin_manifest` (QA-03) | declarative plugin documents (`parse_manifest`) | accepted manifest round-trips (serialize → parse → equal) |
| `declarative_formats` (QA-03) | JSON / TOML / YAML files a declarative app edits, key path and value | an accepted edit re-parses |
| `catalog` (QA-03) | signed catalog index: signature / key decoding, document | accepted catalog round-trips |
| `team_bundle` (QA-03) | team bundles incl. the `policy` section (`parse_bundle`) | accepted bundle is accepted again after serializing |
| `inbound_json` (QA-03) | proxy request bodies, frame-wise reader (ADR-0013) with a lowered long-string threshold | result equals `serde_json::from_slice` (both fail or both give the same value) |

Seeds live in `fuzz/seeds/<target>/` (built from the unit-test fixtures and docs examples) and are passed to cargo-fuzz next to the cached corpus. A crashing input, once fixed, is committed to `fuzz/regressions/<target>/`; the smoke tests replay seeds and regressions on every `cargo test`.

```bash
cd src-tauri
cp Cargo.lock fuzz/Cargo.lock          # match the app's dependency versions
mkdir -p fuzz/corpus/team_bundle
cargo +nightly fuzz run team_bundle fuzz/corpus/team_bundle fuzz/seeds/team_bundle -- -max_total_time=600
CCS_FUZZ_ITERS=3000000 cargo test --lib fuzz_api   # stable, no nightly needed
```

### Findings

* `config_merge`: the TOML merge helpers panic (`toml_edit`: "root should always be a table") when `remove_toml_item` is applied to a document **root** whose content is fully removed. The app only calls the table-level helpers on roots (`remove_toml_table_like`), so this is not reachable today; the harness uses the same entry points as the app.
* Stable smoke run of 3,000,000 mutated inputs per target (seeded): no crashes in `sse`, `deeplink` or `config_merge`. cargo-fuzz itself was not run locally (no nightly toolchain in the dev container); the targets type-check against the app's lockfile and run nightly in CI.
* QA-03 (2026-12-01): stable smoke run of 1,000,000 mutated inputs per new target (`CCS_FUZZ_ITERS=1000000`, seeded from `fuzz/seeds/`; 25–45 s each): no panic and no invariant violation in `inbound_json`, `plugin_manifest`, `declarative_formats`, `catalog` or `team_bundle`; `local_api` runs 500 connections per `cargo test` (each builds a database and a runtime). cargo-fuzz itself was built locally with nightly but the ASan build of the crate was OOM-killed (15 GB shared machine) and the sanitizer-free build did not fit the disk, so the 10-minute libFuzzer runs happen in the nightly workflow only. No crash, so `fuzz/regressions/` is empty.
