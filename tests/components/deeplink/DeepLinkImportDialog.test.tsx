import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { server } from "../../msw/server";
import { emitTauriEvent } from "../../msw/tauriMocks";
import { TAURI_ENDPOINT } from "../../msw/unhandledInvokes";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

// URL-safe base64 of {"mcpServers":{"a":{"command":"echo","args":["?>"]}}}
// contains '-'/'_' characters that atob() rejects.
const URL_SAFE_CONFIG = Buffer.from(
  JSON.stringify({ mcpServers: { a: { command: "echo", args: ["?>"] } } }),
)
  .toString("base64url")
  .replace(/=+$/, "");

const mcpRequest: DeepLinkImportRequest = {
  version: "v1",
  resource: "mcp",
  apps: "claude",
  config: URL_SAFE_CONFIG,
};

const renderDialog = async (payload: DeepLinkImportRequest) => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
  // Let the listen() registrations resolve before emitting.
  await act(async () => {});
  await act(async () => {
    emitTauriEvent("deeplink-import", payload);
  });
};

describe("DeepLinkImportDialog MCP import gating (CCS-026)", () => {
  it("previews a URL-safe base64 config through the backend and enables Import", async () => {
    expect(URL_SAFE_CONFIG).toMatch(/[-_]/);
    let previewed: DeepLinkImportRequest | undefined;
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/merge_deeplink_config`,
        async ({ request }) =>
          HttpResponse.json(((await request.json()) as any).request),
      ),
      http.post(
        `${TAURI_ENDPOINT}/preview_mcp_deeplink`,
        async ({ request }) => {
          previewed = ((await request.json()) as any).request;
          return HttpResponse.json({
            targetApps: ["claude"],
            writesLiveConfig: false,
            servers: [
              {
                id: "a",
                existing: false,
                server: { command: "echo", args: ["?>"] },
              },
            ],
          });
        },
      ),
    );

    await renderDialog(mcpRequest);

    expect(await screen.findByTestId("mcp-server-a")).toHaveTextContent("echo");
    expect(previewed?.config).toBe(URL_SAFE_CONFIG);
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "deeplink.import" }),
      ).toBeEnabled(),
    );
  });

  it("disables Import when the backend cannot parse the config", async () => {
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/merge_deeplink_config`,
        async ({ request }) =>
          HttpResponse.json(((await request.json()) as any).request),
      ),
      http.post(`${TAURI_ENDPOINT}/preview_mcp_deeplink`, () =>
        HttpResponse.text("Invalid JSON in MCP config", { status: 500 }),
      ),
    );

    await renderDialog({ ...mcpRequest, config: "not-json" });

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "deeplink.import" }),
    ).toBeDisabled();
  });
});
