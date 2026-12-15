import { describe, expect, it } from "vitest";
import {
  isAllowedClaudeEnvKey,
  isDangerousEnvKey,
  isLocalOrPrivateHost,
  splitEndpoints,
  usageHostWarning,
} from "@/lib/deeplinkEnvPolicy";

describe("deep-link env policy (CCS-140)", () => {
  it("allows provider settings and rejects code/traffic-changing keys", () => {
    for (const key of [
      "ANTHROPIC_CUSTOM_HEADERS",
      "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
      "CLAUDE_CODE_SUBAGENT_MODEL",
      "DISABLE_TELEMETRY",
      "API_TIMEOUT_MS",
    ]) {
      expect(isAllowedClaudeEnvKey(key)).toBe(true);
    }
    for (const key of [
      "NODE_OPTIONS",
      "CLAUDE_CODE_SHELL_PREFIX",
      "CLAUDE_CODE_GIT_BASH_PATH",
      "CLAUDE_CODE_SOME_FUTURE_KEY",
      "HTTPS_PROXY",
      "LD_PRELOAD",
      "DYLD_INSERT_LIBRARIES",
      "NODE_TLS_REJECT_UNAUTHORIZED",
      "SOME_OTHER_VAR",
    ]) {
      expect(isAllowedClaudeEnvKey(key)).toBe(false);
    }
    expect(isDangerousEnvKey("https_proxy")).toBe(true);
    expect(isDangerousEnvKey("CLAUDE_CODE_SHELL_PREFIX")).toBe(true);
    expect(isDangerousEnvKey("CLAUDE_CODE_GIT_BASH_PATH")).toBe(true);
    expect(isDangerousEnvKey("SOME_OTHER_VAR")).toBe(false);
  });

  it("needs consent for ANTHROPIC_* keys outside the provider settings", () => {
    for (const key of [
      "ANTHROPIC_BASE_URL",
      "ANTHROPIC_AUTH_TOKEN",
      "ANTHROPIC_API_KEY",
      "ANTHROPIC_MODEL",
      "ANTHROPIC_DEFAULT_SONNET_MODEL",
      "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    ]) {
      expect(isAllowedClaudeEnvKey(key)).toBe(true);
    }
    // Endpoints of the cloud modes a shell may turn on: AWS, GCP or Foundry
    // credentials would go to the link's host.
    for (const key of [
      "ANTHROPIC_BEDROCK_BASE_URL",
      "ANTHROPIC_VERTEX_BASE_URL",
      "ANTHROPIC_FOUNDRY_BASE_URL",
      "ANTHROPIC_FOUNDRY_API_KEY",
      "ANTHROPIC_SOME_FUTURE_KEY",
    ]) {
      expect(isAllowedClaudeEnvKey(key)).toBe(false);
    }
    for (const key of [
      "ANTHROPIC_BEDROCK_BASE_URL",
      "ANTHROPIC_VERTEX_BASE_URL",
      "ANTHROPIC_FOUNDRY_BASE_URL",
      "CLAUDE_CODE_USE_BEDROCK",
    ]) {
      expect(isDangerousEnvKey(key)).toBe(true);
    }
    expect(isDangerousEnvKey("ANTHROPIC_BASE_URL")).toBe(false);
  });

  it("flags loopback/private and foreign usage hosts", () => {
    expect(isLocalOrPrivateHost("127.0.0.1")).toBe(true);
    expect(isLocalOrPrivateHost("192.168.1.5")).toBe(true);
    expect(isLocalOrPrivateHost("[::1]")).toBe(true);
    expect(isLocalOrPrivateHost("api.example.com")).toBe(false);

    expect(
      usageHostWarning("https://api.example.com", "http://127.0.0.1:8080"),
    ).toBe("local");
    expect(
      usageHostWarning("https://api.example.com", "https://usage.other.com"),
    ).toBe("differentHost");
    expect(
      usageHostWarning(
        "https://api.example.com/v1,https://b.example.com",
        "https://api.example.com/usage",
      ),
    ).toBeNull();
    expect(usageHostWarning("https://api.example.com", undefined)).toBeNull();
  });

  it("reads endpoints like the backend: trimmed, empty entries skipped (CCS-201 follow-up)", () => {
    expect(
      splitEndpoints(" ,https://a.example.com , ,https://b.example.com,"),
    ).toEqual(["https://a.example.com", "https://b.example.com"]);
    expect(splitEndpoints(undefined)).toEqual([]);
    expect(splitEndpoints(" , ")).toEqual([]);
    // Rust's trim, not JavaScript's: U+0085 is whitespace, U+FEFF is not.
    expect(splitEndpoints("\u0085,https://a.example.com\u0085")).toEqual([
      "https://a.example.com",
    ]);
    expect(splitEndpoints("\uFEFFhttps://a.example.com")).toEqual([
      "\uFEFFhttps://a.example.com",
    ]);
    expect(
      usageHostWarning(
        "\u0085,https://a.example.com",
        "https://b.example.com/u",
      ),
    ).toBe("differentHost");

    // The primary endpoint is the first non-empty one.
    expect(
      usageHostWarning(",https://a.example.com", "https://b.example.com/u"),
    ).toBe("differentHost");
    expect(
      usageHostWarning(" ,https://a.example.com", "https://a.example.com/u"),
    ).toBeNull();
  });
});
