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

## Translations

Each term maps to one fixed translation. Verbs and compounds follow the noun
(zh 接管 / ja 引き継ぐ, 引き継ぎ中, 引き継ぎ済み).

| Term | zh | zh-TW | ja | Avoid |
|---|---|---|---|---|
| Local routing | 本地路由 | 本地路由 | ローカルルーティング | 本地代理, 本機代理, 代理服务/伺服器, ローカルプロキシ |
| Takeover (routing takeover) | 路由接管（接管） | 路由接管（接管） | ルーティング引き継ぎ（引き継ぎ） | 代理接管, プロキシ引き継ぎ, テイクオーバー |
| Failover | 故障转移 | 故障轉移 | フェイルオーバー | |
| Outbound proxy | 出站代理 / 代理 | 出站代理伺服器 / 代理伺服器 | 送信プロキシ / プロキシ | ルーティング (for the outbound proxy) |
