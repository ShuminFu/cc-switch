import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  SYNC_DB_COMPAT_VERSION,
  SYNC_PROTOCOL_VERSION,
  SYNC_REMOTE_LAYOUT_VERSION,
  SYNC_REMOTE_VERSION_PATH,
} from "@/lib/utils/syncProtocol";

const SYNC_PROTOCOL_RS = path.resolve(
  __dirname,
  "../../src-tauri/src/services/sync_protocol.rs",
);

// Anchored to the start of a declaration line, so a doc comment or a string
// that mentions the constant is never read as its value.
const rustConstant = (source: string, name: string): number => {
  const match = source.match(
    new RegExp(
      `^\\s*(?:pub(?:\\(crate\\))?\\s+)?const ${name}: u32 = (\\d+);`,
      "m",
    ),
  );
  if (!match) throw new Error(`${name} not found in sync_protocol.rs`);
  return Number(match[1]);
};

describe("sync protocol versions (CCS-283)", () => {
  it("match the backend constants", () => {
    const source = fs.readFileSync(SYNC_PROTOCOL_RS, "utf8");

    expect(SYNC_PROTOCOL_VERSION).toBe(
      rustConstant(source, "PROTOCOL_VERSION"),
    );
    expect(SYNC_DB_COMPAT_VERSION).toBe(
      rustConstant(source, "DB_COMPAT_VERSION"),
    );
    expect(SYNC_REMOTE_LAYOUT_VERSION).toBe(
      rustConstant(source, "REMOTE_LAYOUT_VERSION"),
    );
    expect(SYNC_REMOTE_VERSION_PATH).toBe(
      `v${rustConstant(source, "REMOTE_LAYOUT_VERSION")}/db-v${rustConstant(source, "DB_COMPAT_VERSION")}`,
    );
  });

  it("reads declarations only, not comments that mention a constant", () => {
    const source = [
      "/// Bumped from `const PROTOCOL_VERSION: u32 = 2;` in v3.",
      "// const DB_COMPAT_VERSION: u32 = 5;",
      "pub(crate) const PROTOCOL_VERSION: u32 = 3;",
      "const DB_COMPAT_VERSION: u32 = 6;",
      "pub const OTHER_PROTOCOL_VERSION: u32 = 9;",
    ].join("\n");

    expect(rustConstant(source, "PROTOCOL_VERSION")).toBe(3);
    expect(rustConstant(source, "DB_COMPAT_VERSION")).toBe(6);
  });
});
