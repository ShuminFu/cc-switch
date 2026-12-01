/**
 * Pure helpers of the deep link import dialog (CCS-1211): decoding and
 * parsing the embedded provider config, and masking secrets for display.
 */
import { logError } from "@/lib/log";

export interface ParsedDeeplinkConfig {
  type: "claude" | "codex" | "gemini";
  env?: Record<string, string>;
  auth?: Record<string, string>;
  tomlConfig?: string;
  raw: Record<string, unknown>;
}

export interface McpImportSummary {
  importedCount: number;
  importedIds: string[];
  failed: Array<{ id: string; error: string }>;
  type?: "mcp";
}

/** Decodes base64 as UTF-8, falling back to a Latin-1 decode. */
export function b64ToUtf8(str: string): string {
  try {
    const binString = atob(str);
    const bytes = Uint8Array.from(binString, (m) => m.codePointAt(0) || 0);
    return new TextDecoder().decode(bytes);
  } catch (e) {
    logError("Failed to decode base64:", e);
    return atob(str);
  }
}

/**
 * Parses the base64 JSON config of a provider link. Claude carries
 * `{ env }`, Codex `{ auth, config: "<toml>" }` and Gemini a flat env map.
 */
export function parseDeeplinkConfig(
  config: string | undefined,
  app: string | undefined,
): ParsedDeeplinkConfig | null {
  if (!config) return null;
  try {
    const parsed = JSON.parse(b64ToUtf8(config)) as Record<string, unknown>;
    if (app === "claude") {
      return {
        type: "claude",
        env: (parsed.env as Record<string, string>) || {},
        raw: parsed,
      };
    }
    if (app === "codex") {
      return {
        type: "codex",
        auth: (parsed.auth as Record<string, string>) || {},
        tomlConfig: (parsed.config as string) || "",
        raw: parsed,
      };
    }
    if (app === "gemini") {
      return {
        type: "gemini",
        env: parsed as Record<string, string>,
        raw: parsed,
      };
    }
    return null;
  } catch (e) {
    logError("Failed to parse config:", e);
    return null;
  }
}

const SENSITIVE_KEY_PARTS = ["TOKEN", "KEY", "SECRET", "PASSWORD"];

/** Shows the first 8 characters of a secret-looking value. */
export function maskValue(key: string, value: string): string {
  const isSensitive = SENSITIVE_KEY_PARTS.some((k) =>
    key.toUpperCase().includes(k),
  );
  if (isSensitive && value.length > 8) {
    return `${value.substring(0, 8)}${"*".repeat(12)}`;
  }
  return value;
}

/** Shows the first 4 characters of an API key. */
export function maskApiKey(apiKey: string | undefined, stars: number): string {
  return apiKey && apiKey.length > 4
    ? `${apiKey.substring(0, 4)}${"*".repeat(stars)}`
    : "****";
}

/** An MCP import result; older backends omit the `type` field. */
export function isMcpImportResult(value: unknown): value is McpImportSummary {
  if (!value || typeof value !== "object") return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.importedCount === "number" &&
    Array.isArray(v.importedIds) &&
    Array.isArray(v.failed)
  );
}
