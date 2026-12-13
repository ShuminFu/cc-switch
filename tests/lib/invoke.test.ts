import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { CommandError, invokeCommand } from "@/lib/api/invoke";
import { server } from "../msw/server";

// CCS-082: Tauri commands reject with plain strings; the API layer must turn
// them into Error objects so `error.message` is never undefined.
describe("invokeCommand", () => {
  it("wraps a string rejection into a CommandError carrying the message", async () => {
    server.use(
      http.post("http://tauri.local/test_proxy_url", () =>
        HttpResponse.text("Invalid proxy URL: nope", { status: 500 }),
      ),
    );

    const error = await invokeCommand("test_proxy_url", { url: "nope" }).catch(
      (e: unknown) => e,
    );

    expect(error).toBeInstanceOf(CommandError);
    expect(error).toBeInstanceOf(Error);
    const commandError = error as CommandError;
    expect(commandError.message).toBe("Invalid proxy URL: nope");
    expect(commandError.command).toBe("test_proxy_url");
    expect(commandError.cause).toBe("Invalid proxy URL: nope");
    expect(String(commandError)).toBe("Invalid proxy URL: nope");
  });

  it("falls back to the command name when the rejection carries no text", async () => {
    server.use(
      http.post("http://tauri.local/get_settings", () =>
        HttpResponse.text("", { status: 500 }),
      ),
    );

    const error = (await invokeCommand("get_settings").catch(
      (e: unknown) => e,
    )) as CommandError;

    expect(error.message).toBeTruthy();
  });
});

describe("invoke import boundary", () => {
  const root = join(__dirname, "..", "..");

  const listSourceFiles = (dir: string): string[] =>
    readdirSync(dir).flatMap((entry) => {
      const full = join(dir, entry);
      if (statSync(full).isDirectory()) return listSourceFiles(full);
      return /\.(ts|tsx)$/.test(entry) ? [full] : [];
    });

  it("only src/lib/api/invoke.ts imports from @tauri-apps/api/core in src/lib/api and src/hooks", () => {
    const offenders = ["src/lib/api", "src/hooks"]
      .flatMap((dir) => listSourceFiles(join(root, dir)))
      .map((file) => relative(root, file).split("\\").join("/"))
      .filter((file) => file !== "src/lib/api/invoke.ts")
      .filter((file) =>
        /from\s+["']@tauri-apps\/api\/core["']/.test(
          readFileSync(join(root, file), "utf8"),
        ),
      );

    expect(offenders).toEqual([]);
  });
});
