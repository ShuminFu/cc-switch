/**
 * Deep-link provider side-effect policy (CCS-140).
 *
 * Mirrors `is_allowed_claude_env_key` in `src-tauri/src/deeplink/provider.rs`:
 * the backend drops Claude env keys outside this allowlist unless the user
 * confirms them in the import dialog.
 */

/**
 * `CLAUDE_CODE_*` keys known to be plain provider/model tuning. The prefix as a
 * whole is not trusted (`CLAUDE_CODE_SHELL_PREFIX`, `CLAUDE_CODE_GIT_BASH_PATH`
 * run binaries), so unknown keys need consent.
 */
const SAFE_CLAUDE_CODE_KEYS = new Set([
  "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
  "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
  "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
  "CLAUDE_CODE_SUBAGENT_MODEL",
  "CLAUDE_CODE_EFFORT_LEVEL",
  "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
  "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
  "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
  "CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS",
]);

/**
 * `ANTHROPIC_*` keys a provider link needs. The prefix as a whole is not
 * trusted: `ANTHROPIC_BEDROCK_BASE_URL`, `ANTHROPIC_VERTEX_BASE_URL` and
 * `ANTHROPIC_FOUNDRY_BASE_URL` redirect the cloud modes a shell may enable
 * (`CLAUDE_CODE_USE_BEDROCK/VERTEX/FOUNDRY=1`), sending AWS, GCP or Foundry
 * credentials to the link's host, so other keys need consent.
 */
const SAFE_ANTHROPIC_KEYS = new Set([
  "ANTHROPIC_BASE_URL",
  "ANTHROPIC_AUTH_TOKEN",
  "ANTHROPIC_API_KEY",
  "ANTHROPIC_MODEL",
  "ANTHROPIC_SMALL_FAST_MODEL",
  "ANTHROPIC_REASONING_MODEL",
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_FABLE_MODEL",
  "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
  "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
  "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
  "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
  "ANTHROPIC_CUSTOM_HEADERS",
]);

const EXTRA_ALLOWED_KEYS = new Set([
  "API_TIMEOUT_MS",
  "MAX_THINKING_TOKENS",
  "MAX_MCP_OUTPUT_TOKENS",
  "MCP_TIMEOUT",
  "MCP_TOOL_TIMEOUT",
  "BASH_DEFAULT_TIMEOUT_MS",
  "BASH_MAX_TIMEOUT_MS",
  "BASH_MAX_OUTPUT_LENGTH",
]);

/** Env keys a deep link may write without extra confirmation. */
export function isAllowedClaudeEnvKey(key: string): boolean {
  return (
    SAFE_ANTHROPIC_KEYS.has(key) ||
    SAFE_CLAUDE_CODE_KEYS.has(key) ||
    key.startsWith("DISABLE_") ||
    EXTRA_ALLOWED_KEYS.has(key)
  );
}

/** Keys that can run code or intercept traffic; highlighted in the dialog. */
export function isDangerousEnvKey(key: string): boolean {
  const upper = key.toUpperCase();
  return (
    upper === "NODE_OPTIONS" ||
    upper === "LD_PRELOAD" ||
    upper.startsWith("DYLD_") ||
    upper.endsWith("_PROXY") ||
    upper === "NODE_TLS_REJECT_UNAUTHORIZED" ||
    upper === "CLAUDE_CODE_SHELL_PREFIX" ||
    upper === "CLAUDE_CODE_GIT_BASH_PATH" ||
    // Cloud modes and their endpoints: credentials go to the link's host.
    upper.startsWith("CLAUDE_CODE_USE_") ||
    (upper.startsWith("ANTHROPIC_") &&
      upper.endsWith("_BASE_URL") &&
      upper !== "ANTHROPIC_BASE_URL")
  );
}

function hostOf(url: string | undefined | null): string | null {
  if (!url) return null;
  try {
    return new URL(url.trim()).hostname.toLowerCase();
  } catch {
    return null;
  }
}

/** Loopback, link-local or private-network host. */
export function isLocalOrPrivateHost(host: string): boolean {
  const h = host.replace(/^\[|\]$/g, "");
  if (h === "localhost" || h.endsWith(".localhost") || h === "::1") {
    return true;
  }
  if (/^(fc|fd)[0-9a-f]{2}:/i.test(h) || /^fe80:/i.test(h)) return true;
  const m = h.match(/^(\d+)\.(\d+)\.(\d+)\.(\d+)$/);
  if (!m) return false;
  const [a, b] = [Number(m[1]), Number(m[2])];
  return (
    a === 127 ||
    a === 10 ||
    a === 0 ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 169 && b === 254)
  );
}

export type UsageHostWarning = "local" | "differentHost" | null;

/**
 * Rust's `str::trim`: strips Unicode `White_Space`. JavaScript's `trim()`
 * differs: it also strips U+FEFF but keeps U+0085 (NEL).
 */
const RUST_TRIM = /^\p{White_Space}+|\p{White_Space}+$/gu;

/**
 * The comma-separated endpoints of a link, trimmed, without empty entries;
 * the first is the primary. Mirrors `split_endpoints` in
 * `src-tauri/src/deeplink/provider.rs`, so the dialog lists what is imported.
 */
export function splitEndpoints(endpoint: string | undefined | null): string[] {
  return (endpoint ?? "")
    .split(",")
    .map((entry) => entry.replace(RUST_TRIM, ""))
    .filter((entry) => entry.length > 0);
}

/**
 * Warn when the usage script would talk to a loopback/private host, or to a
 * host other than the provider endpoint (the API key may be sent there).
 */
export function usageHostWarning(
  endpoint: string | undefined | null,
  usageBaseUrl: string | undefined | null,
): UsageHostWarning {
  const usageHost = hostOf(usageBaseUrl);
  if (!usageHost) return null;
  if (isLocalOrPrivateHost(usageHost)) return "local";
  const endpointHost = hostOf(splitEndpoints(endpoint)[0]);
  if (endpointHost && endpointHost !== usageHost) return "differentHost";
  return null;
}
