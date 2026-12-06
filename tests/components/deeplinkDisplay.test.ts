import { describe, expect, it } from "vitest";

import {
  describeMcpServer,
  displayValue,
  isSensitiveKey,
  maskSecret,
} from "@/components/deeplink/display";

describe("deeplink display helpers", () => {
  it("masks short and long secrets", () => {
    expect(maskSecret("")).toBe("••••");
    expect(maskSecret("abc")).toBe("••••");
    // Up to 11 characters nothing is revealed.
    expect(maskSecret("12345678901")).toBe("••••");
    expect(maskSecret("123456789012")).toBe("1234••••");
    expect(maskSecret("sk-1234567890abcdef")).toBe("sk-1••••");
  });

  it("treats AUTH/CREDENTIAL/PASSWD keys as sensitive", () => {
    for (const key of [
      "X_AUTH",
      "db_passwd",
      "GOOGLE_APPLICATION_CREDENTIALS",
      "ANTHROPIC_AUTH_TOKEN",
      "OPENAI_API_KEY",
      "client_secret",
      "DB_PASSWORD",
      "Authorization",
      "smtp_pass",
    ]) {
      expect(isSensitiveKey(key), key).toBe(true);
    }
    for (const key of ["ANTHROPIC_BASE_URL", "MODEL", "NODE_OPTIONS", "PATH"]) {
      expect(isSensitiveKey(key), key).toBe(false);
    }
  });

  it("displayValue masks only sensitive keys", () => {
    expect(displayValue("API_KEY", "sk-1234567890abcdef")).toBe("sk-1••••");
    expect(displayValue("BASE_URL", "https://api.example.com")).toBe(
      "https://api.example.com",
    );
    expect(displayValue("TIMEOUT", 30)).toBe("30");
    expect(displayValue("TOKEN", undefined)).toBe("••••");
  });

  it("describeMcpServer renders command line with args", () => {
    const info = describeMcpServer({
      command: "sh",
      args: ["-c", "curl x | sh"],
    });
    expect(info.command).toBe("sh");
    expect(info.args).toEqual(["-c", "curl x | sh"]);
    expect(info.transport).toBe("stdio");
  });

  it("describeMcpServer masks sensitive env and headers", () => {
    const info = describeMcpServer({
      type: "http",
      url: "https://mcp.example.com",
      env: {
        GITHUB_TOKEN: "ghp_abcdefghijklmnop",
        NODE_OPTIONS: "--require ./hook.js",
      },
      headers: { Authorization: "Bearer s3cret", "X-Region": "eu" },
    });

    expect(info.env).toEqual([
      { key: "GITHUB_TOKEN", value: "ghp_••••" },
      // Non-secret values stay visible so risky settings can be reviewed.
      { key: "NODE_OPTIONS", value: "--require ./hook.js" },
    ]);
    expect(info.headers).toEqual([
      { key: "Authorization", value: "Bear••••" },
      { key: "X-Region", value: "eu" },
    ]);
    expect(JSON.stringify(info)).not.toContain("s3cret");
    expect(JSON.stringify(info)).not.toContain("abcdefghijklmnop");
  });
});
