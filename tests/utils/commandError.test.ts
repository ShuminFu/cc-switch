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

  it("model fetch errors pick the toast by code, never by text (CCS-239)", async () => {
    const { showFetchModelsError } = await import("@/lib/api/model-fetch");
    const toastFor = (err: unknown) => {
      showFetchModelsError(err, t as any);
      return toastError.mock.lastCall?.[0];
    };
    const fetchError = (code: string, params = {}) => ({
      code,
      params,
      message: "Zeitüberschreitung",
    });

    expect(toastFor(fetchError("unauthorized", { status: 401 }))).toBe(
      "t:providerForm.fetchModelsAuthFailed",
    );
    expect(toastFor(fetchError("not_found", { status: 404 }))).toBe(
      "t:providerForm.fetchModelsEndpointNotFound",
    );
    expect(toastFor(fetchError("timeout"))).toBe(
      "t:providerForm.fetchModelsTimeout",
    );
    expect(toastFor(fetchError("network"))).toBe(
      "t:providerForm.fetchModelsNetworkError",
    );
    // A 2xx body that is not a model list has its own message.
    expect(toastFor(fetchError("parse"))).toBe(
      "t:providerForm.fetchModelsInvalidResponse",
    );
    expect(toastFor(fetchError("missing_api_key"))).toBe(
      "t:providerForm.fetchModelsNeedApiKey",
    );
    // Any other status is named (CCS-239 follow-up); text that only looks
    // like a status gets the generic message.
    expect(
      toastFor(
        fetchError("http_status", {
          status: 429,
          detail: "HTTP 429: slow down",
        }),
      ),
    ).toBe("t:providerForm.fetchModelsHttpError");
    expect(toastError.mock.lastCall?.[1]).toEqual({
      description: "HTTP 429: slow down",
    });
    showFetchModelsError(
      fetchError("http_status", { status: 500 }),
      ((key: string, opts?: Record<string, unknown>) =>
        `${key}:${JSON.stringify(opts)}`) as any,
    );
    expect(toastError.mock.lastCall).toEqual([
      'providerForm.fetchModelsHttpError:{"status":500}',
      undefined,
    ]);
    expect(toastFor("HTTP 401: nope")).toBe("t:providerForm.fetchModelsFailed");
    // A plain backend message (Codex OAuth) is kept below the generic title.
    expect(
      toastFor({ code: "message", message: "No ChatGPT account available" }),
    ).toBe("t:providerForm.fetchModelsFailed");
    expect(toastError.mock.lastCall?.[1]).toEqual({
      description: "No ChatGPT account available",
    });
    expect(toastFor(new Error("request timed out"))).toBe(
      "t:providerForm.fetchModelsFailed",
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

      const network = "providerForm.fetchModelsNetworkError";
      expect(tr(network)).not.toBe(network);
    },
  );
});
