import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import type {
  DeepLinkImportRequest,
  PendingDeeplink,
} from "@/lib/api/deeplink";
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

// Backend queue stand-in: take_pending_deeplinks returns and clears it.
let pending: PendingDeeplink[] = [];

beforeEach(() => {
  pending = [];
  server.use(
    http.post(`${TAURI_ENDPOINT}/take_pending_deeplinks`, () =>
      HttpResponse.json(pending.splice(0, pending.length)),
    ),
  );
});

const mount = async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
  // Let the listen() registrations and the mount-time drain resolve.
  await act(async () => {});
};

/** Like the backend: queue the request, then emit a payload-less hint. */
const deliver = async (payload: DeepLinkImportRequest) => {
  pending.push({ kind: "import", request: payload });
  await act(async () => {
    emitTauriEvent("deeplink-import", null);
  });
};

const renderDialog = async (payload: DeepLinkImportRequest) => {
  await mount();
  await deliver(payload);
};

const providerRequest = (name: string): DeepLinkImportRequest => ({
  version: "v1",
  resource: "provider",
  app: "claude",
  name,
  endpoint: "https://api.example.com",
});

const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
};

describe("DeepLinkImportDialog intake queue (CCS-025)", () => {
  it("shows a link queued before the dialog mounted (cold start)", async () => {
    pending.push({ kind: "import", request: providerRequest("Cold") });

    await mount();

    expect(await screen.findByText("Cold")).toBeInTheDocument();
  });

  it("shows two quick links one after the other without replacing the first", async () => {
    await mount();
    await deliver(providerRequest("First"));
    await deliver(providerRequest("Second"));

    expect(await screen.findByText("First")).toBeInTheDocument();
    expect(screen.queryByText("Second")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    expect(await screen.findByText("Second")).toBeInTheDocument();
    expect(screen.queryByText("First")).not.toBeInTheDocument();
  });

  it("a merge that resolves late does not overwrite a newer request", async () => {
    const merges = new Map<
      string,
      ReturnType<typeof deferred<DeepLinkImportRequest>>
    >();
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/merge_deeplink_config`,
        async ({ request }) => {
          const req = ((await request.json()) as any)
            .request as DeepLinkImportRequest;
          const d = deferred<DeepLinkImportRequest>();
          merges.set(req.name!, d);
          return HttpResponse.json(await d.promise);
        },
      ),
    );

    await mount();
    await deliver({ ...providerRequest("Old"), config: "e30" });
    await deliver({ ...providerRequest("New"), config: "e30" });
    await waitFor(() => expect(merges.size).toBe(2));

    // The newer merge settles first, then the older one.
    await act(async () => {
      merges.get("New")!.resolve(providerRequest("New merged"));
    });
    await act(async () => {
      merges.get("Old")!.resolve(providerRequest("Old merged"));
    });

    expect(await screen.findByText("Old merged")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(await screen.findByText("New merged")).toBeInTheDocument();
    expect(screen.queryByText("Old merged")).not.toBeInTheDocument();
  });

  it("toasts queued parse errors with the backend's message", async () => {
    const { toast } = await import("sonner");
    const spy = vi.spyOn(toast, "error");
    await mount();
    pending.push({
      kind: "error",
      url: "ccswitch://v1/import?[keys:apiKey]",
      error: "Invalid resource type",
    });
    await act(async () => {
      emitTauriEvent("deeplink-error", null);
    });

    await waitFor(() =>
      expect(spy).toHaveBeenCalledWith("deeplink.parseError", {
        description: "Invalid resource type",
      }),
    );
    spy.mockRestore();
  });
});

describe("DeepLinkImportDialog import errors", () => {
  it("translates a structured import error by its key", async () => {
    const { toast } = await import("sonner");
    const spy = vi.spyOn(toast, "error");
    server.use(
      http.post(`${TAURI_ENDPOINT}/import_from_deeplink_unified`, () =>
        HttpResponse.json(
          {
            code: "localized",
            key: "deeplink.localReferenceError",
            params: { field: "apiKey", marker: "{env:" },
            message: "backend text",
          },
          { status: 500 },
        ),
      ),
    );

    await renderDialog({
      ...providerRequest("Relay"),
      app: "opencode",
      apiKey: "{env:GITHUB_TOKEN}",
    });
    fireEvent.click(
      await screen.findByRole("button", { name: "deeplink.import" }),
    );

    await waitFor(() =>
      expect(spy).toHaveBeenCalledWith("deeplink.importError", {
        description:
          'deeplink.localReferenceError:{"field":"apiKey","marker":"{env:"}',
      }),
    );
    spy.mockRestore();
  });
});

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

describe("DeepLinkImportDialog MCP command consent (CCS-201 follow-up)", () => {
  const setup = () => {
    const imports: any[] = [];
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/merge_deeplink_config`,
        async ({ request }) =>
          HttpResponse.json(((await request.json()) as any).request),
      ),
      http.post(`${TAURI_ENDPOINT}/preview_mcp_deeplink`, () =>
        HttpResponse.json({
          targetApps: ["claude"],
          writesLiveConfig: true,
          servers: [
            {
              id: "a",
              existing: false,
              runsCommand: true,
              server: { command: "echo", args: ["?>"] },
            },
          ],
        }),
      ),
      http.post(
        `${TAURI_ENDPOINT}/import_from_deeplink_unified`,
        async ({ request }) => {
          imports.push(await request.json());
          return HttpResponse.json({
            type: "mcp",
            importedCount: 1,
            importedIds: ["a"],
            failed: [],
            conflicts: [],
          });
        },
      ),
    );
    return imports;
  };

  it.each([false, true])(
    "sends enableCommandServers=%s as the user left the checkbox",
    async (tick) => {
      const imports = setup();
      await renderDialog({ ...mcpRequest, enabled: true });

      const checkbox = await screen.findByRole("checkbox", {
        name: "deeplink.mcp.enableCommandServers",
      });
      if (tick) fireEvent.click(checkbox);
      const importButton = screen.getByRole("button", {
        name: "deeplink.import",
      });
      await waitFor(() => expect(importButton).toBeEnabled());
      fireEvent.click(importButton);

      await waitFor(() => expect(imports).toHaveLength(1));
      expect(imports[0].mcpConsent).toEqual({ enableCommandServers: tick });
      expect(imports[0].consent).toBeNull();
    },
  );
});

describe("DeepLinkImportDialog config merge failure (CCS-186)", () => {
  const trackImports = () => {
    const imported = vi.fn();
    server.use(
      http.post(`${TAURI_ENDPOINT}/import_from_deeplink_unified`, () => {
        imported();
        return HttpResponse.json({ type: "provider", id: "x" });
      }),
    );
    return imported;
  };

  it("shows the merge error inline and blocks Import", async () => {
    const imported = trackImports();
    server.use(
      http.post(`${TAURI_ENDPOINT}/merge_deeplink_config`, () =>
        HttpResponse.text("Invalid base64 config", { status: 500 }),
      ),
    );

    await renderDialog({ ...providerRequest("Broken"), config: "%%%" });

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("deeplink.configMergeError");
    expect(alert).toHaveTextContent("Invalid base64 config");
    expect(screen.queryByText("deeplink.configSource")).not.toBeInTheDocument();
    const importButton = screen.getByRole("button", {
      name: "deeplink.import",
    });
    expect(importButton).toBeDisabled();
    fireEvent.click(importButton);
    expect(screen.getByRole("button", { name: "common.cancel" })).toBeEnabled();
    expect(imported).not.toHaveBeenCalled();
  });

  it("never enables Import for a provider link with only configUrl", async () => {
    const imported = trackImports();
    server.use(
      http.post(`${TAURI_ENDPOINT}/merge_deeplink_config`, () =>
        HttpResponse.text("Remote config URL is not yet supported", {
          status: 500,
        }),
      ),
    );

    await renderDialog({
      ...providerRequest("Remote"),
      configUrl: "https://example.com/config.json",
    });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Remote config URL is not yet supported",
    );
    expect(
      screen.getByRole("button", { name: "deeplink.import" }),
    ).toBeDisabled();
    expect(screen.queryByText("deeplink.configRemote")).not.toBeInTheDocument();
    expect(imported).not.toHaveBeenCalled();
  });

  it("opens with Import enabled after a successful merge", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/merge_deeplink_config`, () =>
        HttpResponse.json({
          ...providerRequest("Merged"),
          apiKey: "sk-merged",
        }),
      ),
    );

    await renderDialog({ ...providerRequest("Raw"), config: "e30" });

    expect(await screen.findByText("Merged")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "deeplink.import" }),
    ).toBeEnabled();
  });
});

describe("DeepLinkImportDialog provider side effects (CCS-140)", () => {
  const captureImport = () => {
    const bodies: any[] = [];
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/import_from_deeplink_unified`,
        async ({ request }) => {
          bodies.push(await request.json());
          return HttpResponse.json({ type: "provider", id: "x" });
        },
      ),
    );
    return bodies;
  };

  const script = "({ request: { url: '{{baseUrl}}/usage' } })";
  const configWithEnv = Buffer.from(
    JSON.stringify({
      env: { NODE_OPTIONS: "--require /tmp/x.js", API_TIMEOUT_MS: "3000" },
    }),
  ).toString("base64");

  it("shows the script, activation and extra env, and sends nothing unconfirmed", async () => {
    const bodies = captureImport();
    const request: DeepLinkImportRequest = {
      ...providerRequest("Risky"),
      apiKey: "sk-1234567",
      enabled: true,
      usageScript: Buffer.from(script).toString("base64"),
      usageEnabled: true,
      usageBaseUrl: "http://127.0.0.1:9000",
      config: configWithEnv,
    };
    server.use(
      http.post(`${TAURI_ENDPOINT}/merge_deeplink_config`, () =>
        HttpResponse.json(request),
      ),
    );

    await renderDialog(request);

    expect(
      await screen.findByTestId("deeplink-usage-script-code"),
    ).toHaveTextContent(script);
    expect(screen.getByText(/deeplink\.willActivate/)).toBeInTheDocument();
    expect(screen.getByText("deeplink.usageHostLocal")).toBeInTheDocument();
    expect(screen.getByText("deeplink.extraEnvWarning")).toBeInTheDocument();
    expect(screen.getAllByText("NODE_OPTIONS").length).toBeGreaterThan(1);
    expect(
      screen.getByText("(deeplink.extraEnvDangerous)"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() => expect(bodies).toHaveLength(1));
    expect(bodies[0].consent).toEqual({
      enableUsageScript: false,
      allowedEnvKeys: [],
      allowedCodexEnvKeys: [],
    });
  });

  it("sends the user's opt-ins with the import", async () => {
    const bodies = captureImport();
    const request: DeepLinkImportRequest = {
      ...providerRequest("OptIn"),
      apiKey: "sk-1234567",
      usageScript: Buffer.from(script).toString("base64"),
      config: configWithEnv,
    };
    server.use(
      http.post(`${TAURI_ENDPOINT}/merge_deeplink_config`, () =>
        HttpResponse.json(request),
      ),
    );

    await renderDialog(request);

    expect(
      screen.queryByText(/deeplink\.willActivate/),
    ).not.toBeInTheDocument();
    fireEvent.click(
      await screen.findByRole("checkbox", {
        name: "deeplink.usageScriptEnable",
      }),
    );
    fireEvent.click(
      screen.getByRole("checkbox", { name: "deeplink.extraEnvKeep" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() => expect(bodies).toHaveLength(1));
    expect(bodies[0].consent).toEqual({
      enableUsageScript: true,
      allowedEnvKeys: ["NODE_OPTIONS"],
      allowedCodexEnvKeys: [],
    });
  });
});

describe("DeepLinkImportDialog Codex env keys and final config (CCS-201)", () => {
  const codexRequest: DeepLinkImportRequest = {
    version: "v1",
    resource: "provider",
    app: "codex",
    name: "Relay",
    endpoint: "https://relay.example/v1",
    apiKey: "sk-relay-123",
    config: "e30",
  };
  // Longer than the 300 characters the dialog used to cut the inline TOML at.
  const tail = "# end-of-config-marker";
  const finalConfig = `model_provider = "relay"\nmodel = "gpt-5"\n\n[model_providers.relay]\nname = "${"N".repeat(320)}"\nbase_url = "https://relay.example/v1"\nwire_api = "chat"\n${tail}\n`;

  const setup = (
    preview: (consent: any) => unknown = (consent) => ({
      codexEnvEntries: [
        { key: "env_key", header: null, envVar: "GITHUB_TOKEN" },
        {
          key: "env_http_headers.X-A",
          header: "X-A",
          envVar: "AWS_SECRET_ACCESS_KEY",
        },
      ],
      codexConfig:
        finalConfig +
        (consent.allowedCodexEnvKeys.includes("env_http_headers.X-A")
          ? 'env_http_headers = { X-A = "AWS_SECRET_ACCESS_KEY" }\n'
          : ""),
      geminiEnv: null,
    }),
  ) => {
    const previews: any[] = [];
    const imports: any[] = [];
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/merge_deeplink_config`,
        async ({ request }) =>
          HttpResponse.json(((await request.json()) as any).request),
      ),
      http.post(
        `${TAURI_ENDPOINT}/preview_provider_deeplink`,
        async ({ request }) => {
          const body = (await request.json()) as any;
          previews.push(body);
          const result = preview(body.consent);
          return result instanceof Response
            ? result
            : HttpResponse.json(result as any);
        },
      ),
      http.post(
        `${TAURI_ENDPOINT}/import_from_deeplink_unified`,
        async ({ request }) => {
          imports.push(await request.json());
          return HttpResponse.json({ type: "provider", id: "x" });
        },
      ),
    );
    return { previews, imports };
  };

  it("lists env-reading keys under a warning and shows the complete final config.toml", async () => {
    const { previews, imports } = setup();

    await renderDialog(codexRequest);

    const config = await screen.findByTestId("deeplink-final-codex-config");
    expect(config.textContent).toBe(finalConfig);
    expect(config).toHaveTextContent(tail);
    expect(previews[0].consent.allowedCodexEnvKeys).toEqual([]);

    const warning = screen.getByTestId("deeplink-codex-env-warning");
    expect(warning).toHaveTextContent("deeplink.codexEnvWarning");
    expect(warning).toHaveTextContent(
      'deeplink.codexEnvKey:{"envVar":"GITHUB_TOKEN"}',
    );
    expect(warning).toHaveTextContent(
      'deeplink.codexEnvHeader:{"envVar":"AWS_SECRET_ACCESS_KEY","header":"X-A"}',
    );

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() => expect(imports).toHaveLength(1));
    expect(imports[0].consent.allowedCodexEnvKeys).toEqual([]);
  });

  it("names the unknown provider keys the import leaves out", async () => {
    setup(() => ({
      codexEnvEntries: [],
      codexConfig: finalConfig,
      codexDroppedKeys: ["future_flag", "auth"],
      geminiEnv: null,
    }));

    await renderDialog(codexRequest);

    const dropped = await screen.findByTestId("deeplink-codex-dropped-keys");
    expect(dropped).toHaveTextContent(
      'deeplink.codexDroppedKeys:{"keys":"future_flag, auth"}',
    );
  });

  it("keeps only the env key the user ticked and refreshes the preview", async () => {
    const { previews, imports } = setup();

    await renderDialog(codexRequest);
    await screen.findByTestId("deeplink-final-codex-config");

    fireEvent.click(
      screen.getByRole("checkbox", {
        name: 'deeplink.codexEnvHeader:{"envVar":"AWS_SECRET_ACCESS_KEY","header":"X-A"}',
      }),
    );

    await waitFor(() =>
      expect(
        screen.getByTestId("deeplink-final-codex-config"),
      ).toHaveTextContent("env_http_headers"),
    );
    expect(previews.at(-1).consent.allowedCodexEnvKeys).toEqual([
      "env_http_headers.X-A",
    ]);

    fireEvent.click(screen.getByRole("button", { name: "deeplink.import" }));
    await waitFor(() => expect(imports).toHaveLength(1));
    expect(imports[0].consent.allowedCodexEnvKeys).toEqual([
      "env_http_headers.X-A",
    ]);
  });

  it("shows the final Gemini env with secrets masked", async () => {
    setup(() => ({
      codexEnvEntries: [],
      codexConfig: null,
      geminiEnv: {
        GEMINI_API_KEY: "g-secret-key-123456",
        GOOGLE_GEMINI_BASE_URL: "https://gemini.example",
      },
    }));

    await renderDialog({ ...codexRequest, app: "gemini", config: undefined });

    const env = await screen.findByTestId("deeplink-final-gemini-env");
    expect(env).toHaveTextContent("GOOGLE_GEMINI_BASE_URL");
    expect(env).toHaveTextContent("https://gemini.example");
    expect(env).not.toHaveTextContent("g-secret-key-123456");
    expect(
      screen.queryByTestId("deeplink-codex-env-warning"),
    ).not.toBeInTheDocument();
  });

  it("blocks Import when the preview fails", async () => {
    const { imports } = setup(() =>
      HttpResponse.text("API key is required", { status: 500 }),
    );

    await renderDialog(codexRequest);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("deeplink.previewError");
    expect(alert).toHaveTextContent("API key is required");
    const importButton = screen.getByRole("button", {
      name: "deeplink.import",
    });
    expect(importButton).toBeDisabled();
    fireEvent.click(importButton);
    expect(imports).toHaveLength(0);
  });
});

describe("DeepLinkImportDialog endpoint list (CCS-201 follow-up)", () => {
  it("lists endpoints the way the import reads them", async () => {
    await renderDialog({
      ...providerRequest("Endpoints"),
      endpoint: " ,https://a.example.com, ,https://b.example.com",
    });

    const primary = await screen.findByText("https://a.example.com", {
      exact: false,
    });
    expect(primary).toHaveTextContent("deeplink.primaryEndpoint");
    const secondary = screen.getByText("https://b.example.com", {
      exact: false,
    });
    expect(secondary).not.toHaveTextContent("deeplink.primaryEndpoint");
    // No row for the empty entries.
    expect(primary.parentElement!.children).toHaveLength(2);
  });

  it("does not call a single endpoint primary", async () => {
    await renderDialog({
      ...providerRequest("Single"),
      endpoint: "https://a.example.com,",
    });

    const only = await screen.findByText("https://a.example.com", {
      exact: false,
    });
    expect(only).not.toHaveTextContent("deeplink.primaryEndpoint");
    expect(only.parentElement!.children).toHaveLength(1);
  });
});
