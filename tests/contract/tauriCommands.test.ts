import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  checkContract,
  countNonLiteralInvokes,
  extractInvokedCommands,
  extractMswCommands,
  extractRegisteredCommands,
  listFiles,
} from "./tauriCommands";

const ROOT = path.resolve(__dirname, "../..");

/**
 * Commands registered in generate_handler! that the frontend does not invoke
 * on purpose. Every entry needs a reason; remove the entry once the command
 * is used or deleted (the contract test flags stale entries).
 */
const UNUSED_COMMAND_ALLOWLIST: Record<string, string> = {
  get_copilot_optimizer_config:
    "Only IPC path to the persisted Copilot optimizer settings that the proxy reads (proxy/handler_context.rs); kept for the settings UI.",
  set_copilot_optimizer_config:
    "Only write path for the persisted Copilot optimizer settings that the proxy reads; removing it would leave the setting unconfigurable.",
};

const read = (file: string) => fs.readFileSync(file, "utf8");

describe("Tauri command contract (CCS-003)", () => {
  const srcFiles = listFiles(path.join(ROOT, "src"), /\.(ts|tsx)$/);
  const testFiles = listFiles(path.join(ROOT, "tests"), /\.(ts|tsx)$/).filter(
    (file) => !file.includes(`${path.sep}contract${path.sep}`),
  );
  const invoked = srcFiles.flatMap((file) =>
    extractInvokedCommands(read(file)),
  );
  const registered = extractRegisteredCommands(
    read(path.join(ROOT, "src-tauri/src/commands/registry.rs")),
  );
  const mocked = testFiles.flatMap((file) => extractMswCommands(read(file)));

  it("parses a plausible number of commands", () => {
    expect(new Set(invoked).size).toBeGreaterThan(100);
    expect(new Set(registered).size).toBeGreaterThan(100);
    expect(new Set(mocked).size).toBeGreaterThan(50);
  });

  it("only uses string-literal command names so the contract can see them", () => {
    const offenders = srcFiles.filter(
      (file) => countNonLiteralInvokes(read(file)) > 0,
    );
    expect(offenders).toEqual([]);
  });

  it("registers every invoked command, mocks only real commands, and has no unlisted dead commands", () => {
    expect(
      checkContract({
        invoked,
        registered,
        mocked,
        unusedAllowlist: UNUSED_COMMAND_ALLOWLIST,
      }),
    ).toEqual({
      invokedButNotRegistered: [],
      mockedButNotRegistered: [],
      registeredButUnused: [],
      staleAllowlist: [],
    });
  });
});

describe("Tauri command contract helpers", () => {
  it("extracts single-line, generic and multi-line invoke literals", () => {
    const source = `
      invoke("get_providers", { app });
      invoke<string | null>("get_common_config_snippet", { appType });
      const x = (await invoke(
        "get_init_error",
      )) as Foo;
      reinvoke("not_this");
    `;
    expect(extractInvokedCommands(source)).toEqual([
      "get_providers",
      "get_common_config_snippet",
      "get_init_error",
    ]);
    expect(countNonLiteralInvokes(source)).toBe(0);
    expect(countNonLiteralInvokes("invoke(name, {})")).toBe(1);
  });

  it("parses generate_handler! entries, skipping comments", () => {
    const lib = `
      .invoke_handler(tauri::generate_handler![
          // section
          commands::get_providers,
          update_tray_menu,
          commands::queryProviderUsage
      ])`;
    expect(extractRegisteredCommands(lib)).toEqual([
      "get_providers",
      "update_tray_menu",
      "queryProviderUsage",
    ]);
  });

  it("extracts MSW handler command names", () => {
    const source =
      "http.post(`${TAURI_ENDPOINT}/get_settings`, h); fetch('http://tauri.local/list_profiles'); http.post(`${TAURI_ENDPOINT}/:command`)";
    expect(extractMswCommands(source)).toEqual([
      "get_settings",
      "list_profiles",
    ]);
  });

  it("fails on a typo in an invoke string", () => {
    const result = checkContract({
      invoked: ["get_provders"],
      registered: ["get_providers"],
      mocked: [],
      unusedAllowlist: { get_providers: "test" },
    });
    expect(result.invokedButNotRegistered).toEqual(["get_provders"]);
  });

  it("fails when MSW mocks a command that does not exist", () => {
    const result = checkContract({
      invoked: ["a"],
      registered: ["a"],
      mocked: ["a", "removed_command"],
      unusedAllowlist: {},
    });
    expect(result.mockedButNotRegistered).toEqual(["removed_command"]);
  });

  it("fails on unused registered commands and stale allowlist entries", () => {
    const result = checkContract({
      invoked: ["a", "b"],
      registered: ["a", "b", "dead", "allowed"],
      mocked: [],
      unusedAllowlist: { allowed: "reason", b: "now used", gone: "removed" },
    });
    expect(result.registeredButUnused).toEqual(["dead"]);
    expect(result.staleAllowlist).toEqual(["b", "gone"]);
  });
});
