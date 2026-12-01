# ADR-0024: Remote companion — headless proxy, named client keys, web dashboard

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** MO-01, MO-02, MO-03, MO-04, MO-05, MO-06, MO-07

## Context

The proxy only ran inside the desktop window, remote clients shared one per-install token (SEC-05) that could not be revoked per device or attributed in usage, and spend, budgets and provider health were only visible in the window. Exposing anything to the LAN widens the attack surface of a process that injects the user's real API keys.

## Decision

- **Headless service (MO-01).** `cc-switch-cli proxy serve` opens the data dir's database (creating it on first run), builds an `AppState` and starts the same `ProxyServer` through `ProxyService::start_headless` (`app_handle = None`, optional `--listen` override that is not saved, no live-config or passthrough takeover, the desktop's proxy switch untouched). Logs go to stderr; SIGINT/SIGTERM stop it gracefully. Features that need app state (Copilot / Codex OAuth refresh, tray, failover persisted as the current provider) are not available headless.
- **One proxy per database.** `ProxyServer::start` takes an OS file lock on `proxy.lock` in the database folder (`proxy/instance_lock.rs`, `File::try_lock`), released on stop or process exit, so a crash never leaves a stale lock. The holder is described in `proxy-instance.json` (on Windows a locked file cannot be read). Servers inside one process share the lock by reference count. The desktop app checks the lock before starting the proxy or a takeover and answers `proxy.running_elsewhere`; at startup it skips restoring takeovers, and the proxy panel shows who holds it.
- **Named client keys (MO-05, schema v34).** `proxy_client_keys` stores `ccsk_` + 256 random bits as a SHA-256 hash (fast hash: keys are random, not passwords), with scopes `proxy`, `read`, `control`, revocation and last use. `proxy_request_logs.client_key_name` attributes usage. The SEC-05 token keeps working as a virtual key named `legacy` (`proxy` + `read`); revoking it sets `proxy_remote_access_token_revoked`. Revocation and dashboard settings are read without the settings cache, so a change made by the other process applies on the next request.
- **One access check, before routing.** The accept loop resolves the client once per request (`access::decide`): loopback peers are trusted unless `--require-key`; `/health` and the static login assets are public; `/ui/api/actions/*` need `control`, other `/ui`, `/status`, `/metrics` need `read`, everything else `proxy`. Unknown keys → 401, missing scope → 403, ten failures per address within 60 s → 429 with `Retry-After`. The identity travels in the request extensions; a `RequestMeta` carries the key name to the usage logger.
- **Dashboard (MO-03).** Off by default (`proxy_web_dashboard`); `/ui` is 404 while off, for everyone. A static bundle embedded in the binary (no inline script or style) under `default-src 'none'` CSP, `nosniff`, `DENY` framing and no referrer. JSON endpoints build every value from an explicit list of fields (aggregates, names, ids, status, timings); bodies, headers, error texts, provider settings and keys are never read into them. Loopback clients must use an IP or `localhost` `Host` (DNS rebinding).
- **Browser sessions and actions (MO-04, MO-06).** `POST /ui/api/session` checks a key and stores it in an `HttpOnly; SameSite=Strict; Path=/ui` cookie (cookies are only honoured on `/ui`). Actions require a same-origin `Origin` (and reject `Sec-Fetch-Site: cross-site`) and, for cookie and loopback sessions, an `x-ccs-csrf` token derived from the key hash (or a per-process secret). Actions call the same code as the UI (`providers.switch` of the local API, through an `ApiContext` registered by the app or the headless service), emit the same events through its `EventSink` and record a `remote_action` activity event. Pause makes model routes answer 503 while the dashboard keeps working. Pairing creates a `read` key that expires after 10 minutes unless used (first use records the device label) and shows `http://<lan-ip>:<port>/ui/login#key=…` as a QR code (`qrcode` crate, SVG); the key is in the fragment, which browsers never send.
- **Remote CLI (MO-07).** `--ssh [user@]host` runs `cc-switch-cli --json …` through the user's own `ssh` (`CC_SWITCH_SSH` overrides the program) and renders the JSON locally; no new listener. Words are POSIX-quoted, mutations are confirmed locally and sent with `--yes`. With `--json`, the CLI now prints errors as `{"error": {code, message, exit}}` on stderr so codes survive the hop.
- **Packaging (MO-02).** `packaging/docker/Dockerfile` (CLI only, uid 10001, `/data` volume, `0.0.0.0:15721`), a systemd user unit and a launchd agent. CI builds the image and checks `/health` and the non-root user.

## Consequences

- LAN exposure stays opt-in (a non-loopback listen address), and every remote request is authenticated per device and revocable.
- `/health` no longer needs the token (it returns only a status and a timestamp).
- The container image is larger than a pure CLI would be, because the CLI links the Tauri library (WebKitGTK shared objects).
- Rate limiting is per process and in memory; restarting the proxy resets it.

## Alternatives considered

- **Argon2 for key hashes:** a per-request cost with no benefit for 256-bit random keys.
- **A separate remote API port:** a second listener to secure; the proxy already has the LAN exposure and the access check.
- **Bearer keys stored in `localStorage` by the dashboard:** readable by any script on the page; an `HttpOnly` cookie plus CSRF token is safer.
- **A pid file instead of an OS lock:** stale after a crash and racy.
