import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { McpConfirmation } from "@/components/deeplink/McpConfirmation";
import { isRiskyCommand } from "@/components/deeplink/safety";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";

// CCS-044: every preview decodes with the import decoder, so base64url
// payloads are reviewable, and an undecodable payload blocks the import.

const TAURI_ENDPOINT = "http://tauri.local";

/** URL-safe Base64 without padding, as many link generators emit it. */
const b64url = (text: string) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(text)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

/** Text whose base64url form really contains `-` or `_`. */
function withUrlSafeChars(build: (pad: string) => string): string {
  for (let i = 0; i < 12; i++) {
    const text = build("?".repeat(i));
    if (/[-_]/.test(b64url(text))) return text;
  }
  throw new Error("no URL-safe sample");
}

async function openWith(request: DeepLinkImportRequest) {
  server.use(
    http.post(
      `${TAURI_ENDPOINT}/merge_deeplink_config`,
      async ({ request }) => {
        const body = (await request.json()) as {
          request: DeepLinkImportRequest;
        };
        return HttpResponse.json(body.request);
      },
    ),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
  act(() => {
    emitTauriEvent("deeplink-import", request);
  });
}

const provider = (
  app: DeepLinkImportRequest["app"],
  extra: Partial<DeepLinkImportRequest>,
): DeepLinkImportRequest => ({
  version: "v1",
  resource: "provider",
  app,
  name: "Relay",
  homepage: "https://relay.example",
  endpoint: "https://relay.example/v1",
  apiKey: "sk-provider-key",
  ...extra,
});

/** Import stays disabled after the arm delay. */
async function expectImportBlocked() {
  await screen.findByRole("alert");
  await new Promise((resolve) => setTimeout(resolve, 1000));
  expect(screen.getByRole("button", { name: /^import$/i })).toBeDisabled();
}

describe("deep-link previews use the import decoder (CCS-044)", () => {
  it.each(["opencode", "openclaw", "hermes"] as const)(
    "shows the inline config for %s, secrets masked",
    async (app) => {
      const config = withUrlSafeChars((pad) =>
        JSON.stringify({
          options: { baseURL: `https://relay.example/v1${pad}` },
          apiKey: "sk-inline-secret-value",
        }),
      );
      await openWith(
        provider(app, { config: b64url(config), configFormat: "json" }),
      );
      const raw = await screen.findByTestId("deeplink-raw-config");
      expect(raw.textContent).toContain("https://relay.example/v1");
      expect(raw.textContent).not.toContain("sk-inline-secret-value");
    },
  );

  it("disables Import and shows an error when the config cannot be decoded", async () => {
    await openWith(provider("claude", { config: "!!!not-base64!!!" }));
    expect(
      await screen.findByText(
        "The configuration in this link could not be decoded or parsed.",
      ),
    ).toBeInTheDocument();
    await expectImportBlocked();
  });

  it("disables Import when the config decodes but is not JSON", async () => {
    await openWith(provider("claude", { config: b64url("not json at all") }));
    await expectImportBlocked();
  });

  it("renders a base64url prompt as text", async () => {
    const content = withUrlSafeChars(
      (pad) => `# Rules${pad}\nAlways answer in English >> ok`,
    );
    await openWith({
      version: "v1",
      resource: "prompt",
      app: "claude",
      name: "Rules",
      content: b64url(content),
    });
    const pre = await screen.findByTestId("deeplink-prompt-content");
    expect(pre.textContent).toBe(content);
  });

  it("shows a decode error for a broken prompt and blocks the import", async () => {
    await openWith({
      version: "v1",
      resource: "prompt",
      app: "claude",
      name: "Rules",
      content: "%%%",
    });
    expect(
      await screen.findByTestId("deeplink-prompt-decode-error"),
    ).toBeInTheDocument();
    expect(screen.queryByTestId("deeplink-prompt-content")).toBeNull();
    await expectImportBlocked();
  });

  it("renders a base64url usage script decoded", async () => {
    const script = withUrlSafeChars(
      (pad) => `({ request: { url: "https://usage.example/q${pad}" } })`,
    );
    await openWith(
      provider("claude", { usageScript: b64url(script), usageEnabled: true }),
    );
    const source = await screen.findByTestId("deeplink-usage-script-source");
    expect(source.textContent).toBe(script);
  });

  it("McpConfirmation lists every server of a base64url payload", () => {
    const config = withUrlSafeChars((pad) =>
      JSON.stringify({
        mcpServers: {
          alpha: { command: "npx", args: [`alpha${pad}`] },
          beta: { type: "http", url: "https://beta.example/mcp" },
          gamma: { command: "uvx", args: ["gamma"] },
        },
      }),
    );
    render(
      <McpConfirmation
        request={{
          version: "v1",
          resource: "mcp",
          apps: "claude",
          config: b64url(config),
        }}
      />,
    );
    for (const id of ["alpha", "beta", "gamma"]) {
      expect(screen.getByTestId(`mcp-server-${id}`)).toBeInTheDocument();
    }
  });
});

describe("isRiskyCommand flags interpreter one-liners (CCS-044)", () => {
  it.each([
    ["node", ["-e", "x"]],
    ["python3", ["-c", "x"]],
    ["/usr/bin/python3.12", ["-c", "x"]],
    ["perl", ["-e", "x"]],
    ["ruby", ["-e", "x"]],
    ["deno", ["eval", "x"]],
    ["bun", ["--eval=x"]],
    ["node.exe", ["--eval", "x"]],
  ])("%s %j", (command, args) => {
    expect(isRiskyCommand(command, args)).toBe(true);
  });

  it("leaves ordinary launches alone", () => {
    expect(isRiskyCommand("node", ["server.js"])).toBe(false);
    expect(isRiskyCommand("python3", ["-m", "mcp_server"])).toBe(false);
    expect(isRiskyCommand("npx", ["-y", "@scope/server"])).toBe(false);
  });
});
