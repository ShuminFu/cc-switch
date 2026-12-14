import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CommandError, invokeCommand } from "@/lib/api/invoke";
import { getCommandErrorInfo, translateCommandError } from "@/utils/errorUtils";
import { server } from "../msw/server";

const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: { error: (...args: unknown[]) => toastError(...args) },
}));

// CCS-197: structured backend errors are translated by key/code, with the
// backend message only as a fallback.
const t = (key: string, opts?: Record<string, unknown>) =>
  key === "known.key"
    ? `translated ${String(opts?.n ?? "")}`.trim()
    : key.startsWith("providerForm.")
      ? `t:${key}`
      : key;

const rejectWith = (command: string, body: Record<string, unknown>) =>
  server.use(
    http.post(`http://tauri.local/${command}`, () =>
      HttpResponse.json(body, { status: 500 }),
    ),
  );

describe("structured command errors", () => {
  beforeEach(() => toastError.mockReset());

  it("keeps code, key and params on the CommandError", async () => {
    rejectWith("upsert_mcp_server", {
      code: "localized",
      key: "mcp.error.commandRequired",
      params: {},
      message: "A stdio MCP server needs a command",
    });
    const error = (await invokeCommand("upsert_mcp_server").catch(
      (e: unknown) => e,
    )) as CommandError;
    expect(error).toBeInstanceOf(CommandError);
    expect(error.message).toBe("A stdio MCP server needs a command");
    expect(error.code).toBe("localized");
    expect(error.key).toBe("mcp.error.commandRequired");
    expect(getCommandErrorInfo(error)?.key).toBe("mcp.error.commandRequired");
  });

  it("translates by key and falls back when the key is unknown", () => {
    const known = { code: "localized", key: "known.key", params: { n: 2 } };
    expect(translateCommandError(known, t)).toBe("translated 2");
    expect(
      translateCommandError(
        { code: "localized", key: "backend.only", params: {} },
        t,
      ),
    ).toBe("");
    expect(translateCommandError("plain string error", t)).toBe("");
  });

  it("model fetch errors pick the toast by status or key, not by text", async () => {
    const { showFetchModelsError } = await import("@/lib/api/model-fetch");
    showFetchModelsError(
      { code: "http_status", params: { status: 401 }, message: "x" },
      t as any,
    );
    expect(toastError).toHaveBeenLastCalledWith(
      "t:providerForm.fetchModelsAuthFailed",
    );
    showFetchModelsError(
      {
        code: "localized",
        key: "providerForm.fetchModelsTimeout",
        params: {},
        message: "Zeitüberschreitung",
      },
      t as any,
    );
    expect(toastError).toHaveBeenLastCalledWith(
      "t:providerForm.fetchModelsTimeout",
    );
    // A 2xx body that is not a model list has its own key.
    showFetchModelsError(
      {
        code: "localized",
        key: "providerForm.fetchModelsInvalidResponse",
        params: {},
        message: "Failed to parse response: x",
      },
      t as any,
    );
    expect(toastError).toHaveBeenLastCalledWith(
      "t:providerForm.fetchModelsInvalidResponse",
    );
    // Plain strings still go through the text fallback.
    showFetchModelsError("HTTP 404: nope", t as any);
    expect(toastError).toHaveBeenLastCalledWith(
      "t:providerForm.fetchModelsEndpointNotFound",
    );
  });
});

describe("backend-keyed messages exist in every locale (CCS-180/135)", () => {
  it.each(["en", "zh", "zh-TW", "ja"])(
    "%s resolves the keys with their params",
    async (lng) => {
      const { default: i18next } = await import("i18next");
      const resources = (await import(`@/i18n/locales/${lng}.json`)).default;
      const i18n = i18next.createInstance();
      await i18n.init({
        lng,
        resources: { [lng]: { translation: resources } },
      });
      const tr = i18n.t.bind(i18n) as unknown as (
        key: string,
        opts?: Record<string, unknown>,
      ) => string;

      const child = translateCommandError(
        {
          code: "localized",
          key: "provider.universal_child_current",
          params: { app: "claude", id: "universal-claude-u1" },
        },
        tr,
      );
      expect(child).toContain("universal-claude-u1");
      expect(child).toContain("claude");

      const env = translateCommandError(
        {
          code: "localized",
          key: "env.error.processEnvNotDeletable",
          params: { name: "ANTHROPIC_API_KEY" },
        },
        tr,
      );
      expect(env).toContain("ANTHROPIC_API_KEY");
      expect(env).not.toContain("{{");
    },
  );
});
