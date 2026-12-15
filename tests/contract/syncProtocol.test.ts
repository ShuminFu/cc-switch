import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  SYNC_DB_COMPAT_VERSION,
  SYNC_PROTOCOL_VERSION,
} from "@/lib/utils/syncProtocol";

const SYNC_PROTOCOL_RS = path.resolve(
  __dirname,
  "../../src-tauri/src/services/sync_protocol.rs",
);

const rustConstant = (source: string, name: string): number => {
  const match = source.match(
    new RegExp(`\\bconst ${name}: u32 = (\\d+);`, "m"),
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
  });
});
