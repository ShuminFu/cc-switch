# Spike: proxy takeover for OpenCode, OpenClaw and Hermes (FEAT-12)

## Question

Can the local proxy (failover, usage tracking, spend limits) serve the *additive* apps
(OpenCode, OpenClaw, Hermes), which keep several providers in their config at once?

## Findings

| App | Upstream protocol(s) | How a provider is configured | Takeover approach |
|---|---|---|---|
| OpenCode | per provider: OpenAI-compatible, Anthropic, Google (via `@ai-sdk/*` npm packages) | `opencode.json` → `provider.<id>.options.baseURL` + `apiKey` | rewrite `baseURL` of each managed provider to `http://127.0.0.1:<port>/opencode/<id>` |
| OpenClaw | OpenAI-compatible / Anthropic per provider | `openclaw.json` → `models.providers.<id>.baseUrl` | same pattern, `/openclaw/<id>` |
| Hermes | OpenAI-compatible chat | `config.yaml` → provider `base_url` | same pattern, `/hermes/<id>` |

* Because several providers are active at once, the proxy route must carry the **provider id**
  (`/<app>/<provider-id>/...`) instead of using a single "current provider".
* Failover then means "this provider's failover queue", which does not exist for additive apps today.
  A first version should therefore offer **usage tracking + spend limits only**, without failover.
* The protocol bridges are not needed: each provider speaks its own protocol, the proxy forwards it as-is
  (passthrough path in `response_processor.rs`), which already collects usage for Anthropic and OpenAI shapes.

## Recommendation: go, in two steps

1. **Passthrough tracking**: add `/<app>/<provider-id>/*` routes that forward to the provider's real base URL
   with its credentials and record usage. Takeover rewrites only providers the user opts in.
2. **Per-provider fallback** (later): optional fallback provider per additive provider, reusing the circuit breaker.

Follow-up tickets: route + takeover writer per app, UI toggle per additive provider, e2e scenario per protocol.
