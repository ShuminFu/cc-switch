import { act, render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.setConfig({ testTimeout: 20_000 });

/**
 * CCS-098: an editor must only mount its own app's data hooks. Opening the
 * Claude editor used to fetch opencode/openclaw/hermes provider lists and the
 * Codex/Gemini common-config snippets.
 */

vi.mock("@/components/JsonEditor", () => ({
  default: ({ value }: { value: string }) => (
    <textarea data-testid="json-editor" value={value} readOnly />
  ),
}));

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

type Call = { command: string; payload: Record<string, unknown> };
let calls: Call[] = [];
const record = async ({ request }: { request: Request }) => {
  const url = new URL(request.url);
  if (url.host !== "tauri.local") return;
  const text = await request.clone().text();
  calls.push({
    command: url.pathname.slice(1),
    payload: text ? JSON.parse(text) : {},
  });
};

beforeEach(() => {
  calls = [];
  server.events.on("request:start", record);
});
afterEach(() => {
  server.events.removeListener("request:start", record);
});

async function mountEditor(appId: "claude" | "codex" | "gemini" | "openclaw") {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={appId}
        submitLabel="save"
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />
    </QueryClientProvider>,
  );
  await screen.findByRole("button", { name: "save" });
  // Let mount effects and queries settle.
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
}

const providerListCallsFor = (apps: string[]) =>
  calls.filter(
    (c) =>
      (c.command === "get_providers" || c.command === "get_current_provider") &&
      apps.includes(String(c.payload.app)),
  );

const snippetCallsFor = (apps: string[]) =>
  calls.filter(
    (c) =>
      c.command === "get_common_config_snippet" &&
      apps.includes(String(c.payload.appType)),
  );

describe("ProviderForm app-scoped IPC (CCS-098)", () => {
  it("the Claude editor makes no provider-list IPC for additive apps and loads no Codex/Gemini snippet", async () => {
    await mountEditor("claude");

    expect(providerListCallsFor(["opencode", "openclaw", "hermes"])).toEqual(
      [],
    );
    expect(snippetCallsFor(["codex", "gemini"])).toEqual([]);
    // Positive control: the Claude snippet itself is still loaded.
    expect(snippetCallsFor(["claude"])).toHaveLength(1);
  });

  it("the Codex editor loads only the Codex snippet", async () => {
    await mountEditor("codex");
    expect(snippetCallsFor(["codex"])).toHaveLength(1);
    expect(snippetCallsFor(["claude", "gemini"])).toEqual([]);
    expect(providerListCallsFor(["opencode", "openclaw", "hermes"])).toEqual(
      [],
    );
  });

  it("the Gemini editor loads only the Gemini snippet", async () => {
    await mountEditor("gemini");
    expect(snippetCallsFor(["gemini"])).toHaveLength(1);
    expect(snippetCallsFor(["claude", "codex"])).toEqual([]);
  });

  it("the OpenClaw editor still loads its own provider list only", async () => {
    await mountEditor("openclaw");
    expect(providerListCallsFor(["openclaw"]).length).toBeGreaterThan(0);
    expect(providerListCallsFor(["opencode", "hermes"])).toEqual([]);
    expect(snippetCallsFor(["claude", "codex", "gemini"])).toEqual([]);
  });
});
