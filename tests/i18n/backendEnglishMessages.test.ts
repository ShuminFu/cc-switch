import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  ENGLISH_CHECKED_FILES,
  scanFile,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-backend-i18n.mjs";

type Hit = { kind: string; lit: string };
const flagged = (src: string, rel: string) =>
  scanFile(rel, src)
    .filter((h: Hit) => h.kind === "flagged")
    .map((h: Hit) => h.lit);

const PROFILE = "services/profile.rs";

// I18N-04: English-only user-facing strings slip past the CJK-based check, so
// the known user-facing files are also checked for English prose literals.
describe("backend English-only user-facing strings (I18N-04)", () => {
  it("covers the profile warnings", () => {
    expect(ENGLISH_CHECKED_FILES.has(PROFILE)).toBe(true);
  });

  it("flags a planted English format!/string error in a checked file", () => {
    expect(
      flagged(
        `fn f() { warnings.push(format!("[{app}] provider '{id}' no longer exists, skipped")); }`,
        PROFILE,
      ),
    ).toEqual(["[{app}] provider '{id}' no longer exists, skipped"]);
    expect(
      flagged(
        `fn f() -> AppError { AppError::InvalidInput("Profile name is empty".to_string()) }`,
        PROFILE,
      ),
    ).toEqual(["Profile name is empty"]);
  });

  it("leaves keys, identifiers, logs, tests and allow markers alone", () => {
    const src = [
      `fn a() -> String { crate::tr!("profile.notFound", id) }`,
      `fn b() -> &'static str { "claude-desktop" }`,
      `fn c() -> String { format!("{home}/{rest}") }`,
      `fn d() { log::warn!("[Profile] failed to save the rule match: {e}"); }`,
      `fn e() { let x = "Novita AI"; } // i18n-allow: brand name`,
      `#[cfg(test)]\nmod tests { fn t() { assert_eq!(x, "no longer exists"); } }`,
    ].join("\n");
    expect(flagged(src, PROFILE)).toEqual([]);
  });

  it("does not apply to files outside the known user-facing paths", () => {
    expect(
      flagged(
        `fn f() { Err(format!("Something went wrong: {e}")) }`,
        "services/other.rs",
      ),
    ).toEqual([]);
  });

  it("the shipped profile service passes, and a planted string fails it", () => {
    const file = path.resolve(__dirname, "../../src-tauri/src", PROFILE);
    const src = fs.readFileSync(file, "utf8");
    expect(flagged(src, PROFILE)).toEqual([]);
    const planted = src.replace(
      "impl ProfileService {",
      `impl ProfileService {\n    fn planted() -> String { format!("autosave failed: {e}") }`,
    );
    expect(planted).not.toBe(src);
    expect(flagged(planted, PROFILE)).toEqual(["autosave failed: {e}"]);
  });
});
