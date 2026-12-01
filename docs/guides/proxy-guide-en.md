# CC Switch Proxy Guide

## Overview

The CC Switch proxy is a local HTTP proxy server that manages the API requests
of Claude Code, Codex and Gemini CLI in one place. Main features:

- **Single proxy entry point** - requests from every CLI app are forwarded through the local proxy
- **Automatic failover** - when the current provider fails, the proxy switches to a backup provider
- **Per-app control** - turn the proxy on or off for each app independently
- **Config protection** - the original config is backed up and restored safely when the proxy stops

## Quick start

### 1. Start the proxy

On the CC Switch main screen, click the **Proxy** button in the top-right
corner to open the proxy control panel.

Click **Start Proxy** to start the local proxy server. By default it listens
on `127.0.0.1:15721`.

### 2. Enable takeover per app

Once the proxy is running, choose which apps send their requests through it:

- **Claude** - take over Claude Code API requests
- **Codex** - take over Codex CLI API requests
- **Gemini** - take over Gemini CLI API requests

Use the switch next to each app to enable or disable takeover.

> **Note**: when takeover is enabled, CC Switch edits that app's config file so
> its API endpoint points at the local proxy. The original config is backed up
> safely.

### 3. Use the CLI as usual

With takeover enabled, use each CLI as you normally would. Every request goes
through the CC Switch proxy to the configured provider.

### 4. Stop the proxy

When you no longer need the proxy, click **Stop Proxy**. CC Switch will:

1. shut the proxy server down safely,
2. restore the original config of every app,
3. clear the proxy state.

## Automatic failover

### How it works

The proxy has a built-in failover mechanism:

1. **Health monitoring** - the response status of every provider is tracked in real time
2. **Circuit breaker** - after 5 consecutive failures the breaker opens and the provider is paused
3. **Automatic switch** - once the breaker opens, the next provider in the list is used
4. **Automatic recovery** - after 30 seconds the paused provider is tried again

### Setting up failover

To use failover you need to:

1. add several providers (at least 2) under the app,
2. start the proxy and enable takeover,
3. when the primary provider fails, the proxy switches to a backup automatically.

### Health indicators

Provider cards show a health indicator:

- **Green** - provider is healthy
- **Red** - provider is failing / circuit open
- **Grey** - proxy not in use or not checked yet

## Per-app takeover

Since v3.9.0 takeover can be controlled per app:

- you can take over Claude only and leave Codex on its original config,
- each app's takeover state is managed independently,
- enabling or disabling one app does not affect the others.

### Detecting the takeover state

CC Switch decides whether an app is taken over by looking for its config
backup:

- backup present = taken over
- no backup = not taken over

This way the state is recognised correctly even if CC Switch exited
unexpectedly and was started again.

## Proxy settings

The proxy panel exposes these settings:

| Setting | Default | Description |
|------|--------|------|
| Listen address | 127.0.0.1 | Address the proxy server binds to |
| Listen port | 15721 | Proxy server port |
| Max retries | 3 | Maximum retries when a request fails |
| Request timeout | 120 s | Timeout of a single request |
| Enable logging | Yes | Whether request logs are stored. With logging off, usage is still priced in memory, so budgets, key budgets, TPM limits, latency routing and the cost metric keep working; nothing is written to the request log |

## Network access (LAN)

By default the proxy listens on `127.0.0.1` and only programs on this
computer can use it. To share it on a local network, set the listen address
to `0.0.0.0` (or a LAN address). This needs at least one enabled inbound API
key (Settings → Routing → Inbound API keys), and then:

- every caller on another computer must send a key, as its API key or in the
  `x-cc-switch-key` header; keys can carry budgets, a model allowlist,
  RPM / TPM / concurrency limits, an expiry date and an app scope, and can be
  rotated with a grace period for the previous secret;
- the Claude Desktop gateway (`/claude-desktop/…`) also needs an inbound key
  from other computers; its own token is enough only on this computer. The
  token can be rotated from the inbound keys panel;
- `/metrics` answers requests addressed to `localhost` or carrying a valid
  key (a web page cannot read it through DNS rebinding);
- a request body must arrive within 60 seconds, open connections are capped
  (1024 in total, 64 per computer), and a computer that keeps sending wrong
  keys is held off for a while (HTTP 429) with a single log line.

### Encrypting LAN traffic (TLS)

The proxy speaks plain HTTP, so keys and prompts cross the network
unencrypted. CC Switch does not manage certificates itself; to encrypt LAN
traffic, keep the proxy on `127.0.0.1` and put a TLS reverse proxy in front
of it, for example [Caddy](https://caddyserver.com):

```
# Caddyfile: TLS on port 15722 in front of the proxy on 127.0.0.1:15721
https://cc-switch.lan:15722 {
    tls internal
    reverse_proxy 127.0.0.1:15721 {
        header_up Host 127.0.0.1:15721
    }
}
```

Clients then use `https://cc-switch.lan:15722` as their base URL and send
their inbound key as usual. With `tls internal`, Caddy creates its own
certificate authority: install its root certificate on the clients (or pin
the certificate's fingerprint). Because the reverse proxy forwards to
`127.0.0.1` and rewrites the `Host` header, the proxy sees a local caller:
require a key in the reverse proxy itself (for example with a `@nokey`
matcher on the `x-cc-switch-key` header) or bind the proxy to `0.0.0.0` and
point the reverse proxy at the LAN address instead, so inbound keys stay
mandatory. nginx and Traefik work the same way.

## FAQ

### Q: The proxy fails to start because the port is in use?

A: The default port 15721 may be used by another program. You can:
- close the program that uses the port, or
- change the port in the proxy settings.

### Q: The CLI stops working after enabling takeover?

A: Check that:
1. the proxy server is running (see the proxy panel status),
2. the provider is configured correctly (API key etc.),
3. your network connection works.

### Q: How do I restore the original config?

A: Click **Stop Proxy**; CC Switch restores the original config of every app.

If CC Switch exited unexpectedly, it detects the earlier backup on the next
start, and you can:
- click Stop Proxy to restore the config, or
- keep using the proxy.

### Q: Failover does not kick in?

A: Make sure that:
1. at least 2 providers are configured,
2. the proxy is running and takeover is enabled,
3. you keep in mind that failover only works in proxy mode.

### Q: Does the proxy affect performance?

A: The latency added by the local proxy is very small (usually < 1 ms). With
request logging enabled there can be a small overhead under very frequent
requests.

## Technical details

### Config files

With takeover enabled, CC Switch edits these config files:

| App | Config file | Change |
|------|----------|----------|
| Claude | `~/.claude/settings.json` | `apiBaseUrl` points at the proxy |
| Codex | `~/.codex/config.toml` | `[api] baseUrl` points at the proxy |
| Gemini | `~/.gemini/.env` | `GEMINI_BASE_URL` points at the proxy |

The original config is backed up in the CC Switch database and restored when
the proxy stops.

### Proxy mode

In takeover mode the proxy server:

1. receives the HTTPS requests of the CLI,
2. forwards them to the real API endpoint of the current provider,
3. returns the response to the CLI,
4. records the request log and the provider health.

### Database tables

The proxy uses these database tables:

- `proxy_config` - proxy settings
- `provider_health` - provider health
- `proxy_request_logs` - request logs
- `circuit_breaker_config` - circuit breaker settings
- `proxy_live_backup` - live config backups
