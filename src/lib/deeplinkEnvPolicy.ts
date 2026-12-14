/**
 * Deep-link provider side-effect policy (CCS-140).
 *
 * Mirrors `is_allowed_claude_env_key` in `src-tauri/src/deeplink/provider.rs`:
 * the backend drops Claude env keys outside this allowlist unless the user
 * confirms them in the import dialog.
 */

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
  if (key === "CLAUDE_CODE_SHELL_PREFIX") return false;
  return (
    key.startsWith("ANTHROPIC_") ||
    key.startsWith("CLAUDE_CODE_") ||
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
    upper === "CLAUDE_CODE_SHELL_PREFIX"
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
  const primary = endpoint?.split(",")[0];
  const endpointHost = hostOf(primary);
  if (endpointHost && endpointHost !== usageHost) return "differentHost";
  return null;
}
