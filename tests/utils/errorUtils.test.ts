import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  ERROR_CODE_I18N_KEYS,
  extractErrorCode,
  extractErrorMessage,
  parseBackendError,
  translateBackendError,
} from "@/utils/errorUtils";
import { TomlConfigError, tomlToMcpServer } from "@/utils/tomlUtils";
import en from "@/i18n/locales/en.json";

const lookup = (obj: unknown, key: string): unknown =>
  key
    .split(".")
    .reduce<unknown>(
      (acc, part) =>
        acc && typeof acc === "object"
          ? (acc as Record<string, unknown>)[part]
          : undefined,
      obj,
    );

const walk = (dir: string): string[] =>
  fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? walk(full) : [full];
  });

describe("errorUtils (CCS-129)", () => {
  it("splits the [code] prefix from the message", () => {
    expect(parseBackendError("[mcp.id_empty] id missing")).toEqual({
      code: "mcp.id_empty",
      message: "id missing",
    });
    expect(parseBackendError(new Error("plain failure"))).toEqual({
      message: "plain failure",
    });
    expect(
      extractErrorMessage({ message: "[sync.conflict] remote changed" }),
    ).toBe("remote changed");
    expect(extractErrorCode("no code here")).toBeUndefined();
    // Upper-case markers are message content, not codes.
    expect(extractErrorCode("[SYNC_CONFLICT] remote changed")).toBeUndefined();
    expect(
      parseBackendError("[sync.conflict] [SYNC_CONFLICT] remote changed"),
    ).toEqual({
      code: "sync.conflict",
      message: "[SYNC_CONFLICT] remote changed",
    });
  });

  it("maps known codes to i18n keys and leaves unknown ones to the caller", () => {
    const t = (key: string) => `t:${key}`;
    expect(translateBackendError("[mcp.command_missing] x", t)).toBe(
      "t:mcp.error.commandRequired",
    );
    expect(translateBackendError("[unknown.code] x", t)).toBe("");
    expect(translateBackendError("message without code", t)).toBe("");
  });

  it("every mapped i18n key exists", () => {
    for (const [code, key] of Object.entries(ERROR_CODE_I18N_KEYS)) {
      expect(typeof lookup(en, key), `${code} -> ${key}`).toBe("string");
    }
  });

  it("covers every MCP error code emitted by the backend", () => {
    const srcDir = path.resolve(__dirname, "../../src-tauri/src");
    const codes = new Set<string>();
    for (const file of walk(srcDir).filter((f) => f.endsWith(".rs"))) {
      const text = fs.readFileSync(file, "utf8");
      for (const m of text.matchAll(
        /AppError::coded\(\s*"(mcp\.[a-z0-9_.-]+)"/g,
      )) {
        codes.add(m[1]);
      }
    }
    expect(codes.size).toBeGreaterThan(0);
    for (const code of codes) {
      expect(ERROR_CODE_I18N_KEYS[code], code).toBeDefined();
    }
  });

  it("TOML helpers throw coded errors", () => {
    const codeOf = (text: string) => {
      try {
        tomlToMcpServer(text);
      } catch (e) {
        expect(e).toBeInstanceOf(TomlConfigError);
        return extractErrorCode(e);
      }
      return undefined;
    };
    expect(codeOf("   ")).toBe("toml.empty");
    expect(codeOf('type = "stdio"')).toBe("toml.command_missing");
    expect(codeOf('type = "http"')).toBe("toml.url_missing");
    expect(codeOf('type = "ws"\nurl = "x"')).toBe("toml.unsupported_type");
  });
});
