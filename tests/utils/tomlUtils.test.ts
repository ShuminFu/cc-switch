import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { TomlMcpError, tomlToMcpServer } from "@/utils/tomlUtils";

/**
 * CCS-242: tomlToMcpServer reports problems as error codes that the UI
 * translates, instead of throwing hard-coded Chinese messages.
 */

const ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);
const CJK_RE = /[぀-ヿ㐀-鿿豈-﫿＀-￯]/;

function conversionError(text: string): TomlMcpError {
  try {
    tomlToMcpServer(text);
  } catch (error) {
    expect(error).toBeInstanceOf(TomlMcpError);
    return error as TomlMcpError;
  }
  throw new Error("expected tomlToMcpServer to throw");
}

/** Source text without comments (keeps "://" inside strings). */
function codeWithoutComments(file: string): string {
  return fs
    .readFileSync(path.join(ROOT, file), "utf8")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/(^|[^:"'`\\])\/\/.*$/gm, "$1");
}

describe("tomlToMcpServer error codes (CCS-242)", () => {
  it.each([
    ["empty", "   ", {}],
    ["unrecognizedFormat", "foo = 1", {}],
    ["notObject", '[mcp_servers]\ndemo = "x"', {}],
    ["commandRequired", '[mcp_servers.demo]\ntype = "stdio"\nargs = ["a"]', {}],
    ["urlRequired", '[mcp_servers.demo]\ntype = "sse"', { type: "sse" }],
    ["unsupportedType", 'type = "ws"\nurl = "wss://x"', { type: "ws" }],
  ] as const)("throws %s", (code, text, params) => {
    const error = conversionError(text);
    expect(error.code).toBe(code);
    expect(error.params).toEqual(params);
    expect(error.message).not.toMatch(CJK_RE);
  });

  it.each(["src/utils/tomlUtils.ts", "src/utils/providerConfigUtils.ts"])(
    "%s has no CJK text outside comments",
    (file) => {
      const offending = codeWithoutComments(file)
        .split("\n")
        .filter((line) => CJK_RE.test(line));
      expect(offending).toEqual([]);
    },
  );
});
