# Glossary

One term per concept in the UI and docs (UX-20). Use these exact English terms;
translations should map each term to one fixed translation.

| Term | Meaning | Avoid |
|---|---|---|
| **Local routing** | The local HTTP server CC Switch runs on `127.0.0.1:<port>` (start/stop, listen address, logs). | "local proxy", "proxy server", "proxy mode" |
| **Takeover** (routing takeover) | Per-app redirection: an app's live config is pointed at local routing so its requests flow through CC Switch. Turned on per app. | "proxy takeover", "interception", "hijack" |
| **Failover** | The ordered provider queue that local routing falls back through when a provider fails (with the circuit breaker). | "auto switch" for the queue itself |
| **Routing strategy** | How local routing orders the failover queue per request (priority, round robin, lowest latency). | "load balancing mode" |
| **Outbound proxy** | The optional HTTP/SOCKS proxy CC Switch itself uses to reach the internet (Settings → Network). Not related to local routing. | "global proxy" in new strings |
| **Live config** | The app's own config files on disk (`~/.claude/settings.json`, `~/.codex/config.toml`, …). | "real config" |
| **Stored config** | The provider definition stored in CC Switch's database. | "SSOT" in UI text |
