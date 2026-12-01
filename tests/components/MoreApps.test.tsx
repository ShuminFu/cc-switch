import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { MoreAppsPage } from "@/components/moreApps/MoreAppsPage";
import { PluginSettings } from "@/components/settings/extensions/PluginSettings";
import { PluginTemplateButtons } from "@/components/usageScript/PluginTemplateButtons";
import { DeclarativeExtras } from "@/components/moreApps/DeclarativeExtras";
import type {
  CatalogPluginInfo,
  DeclarativeAppInfo,
  PluginInfo,
  PluginUsageTemplate,
} from "@/lib/api/declarativeApps";
import { server } from "../msw/server";
import { pluginsApi } from "@/lib/api/declarativeApps";
import { CommandError } from "@/lib/tauri";

const toastMock = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock("@/lib/toast", () => ({ toast: toastMock }));

const wrap = (ui: ReactNode) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

const qwen: DeclarativeAppInfo = {
  source: "builtin",
  pluginId: null,
  paths: [{ id: "settings", path: "~/.qwen/settings.json", exists: true }],
  state: { providers: [], current: null, mcpServers: [], skills: [] },
  spec: {
    id: "qwen-code",
    name: "Qwen Code",
    files: [{ id: "settings", path: "~/.qwen/settings.json", format: "json" }],
    provider: {
      fields: [
        { key: "apiKey", required: true },
        { key: "baseUrl", required: true },
        { key: "model", required: true },
      ],
      writes: [{ file: "settings", path: "x", value: "{{apiKey}}" }],
    },
    presets: [
      {
        name: "ModelScope",
        values: {
          baseUrl: "https://api-inference.modelscope.cn/v1",
          model: "Qwen/Qwen3-Coder-480B-A35B-Instruct",
        },
      },
    ],
    mcp: { file: "settings", path: "mcpServers", format: "gemini" },
  },
};

describe("PL-06 more apps page", () => {
  it("adds a provider from a preset and switches to it", async () => {
    const saved: Array<Record<string, unknown>> = [];
    const switched: unknown[] = [];
    server.use(
      http.post("http://tauri.local/list_declarative_apps", () =>
        HttpResponse.json([qwen]),
      ),
      http.post("http://tauri.local/get_mcp_servers", () =>
        HttpResponse.json({}),
      ),
      http.post(
        "http://tauri.local/save_declarative_provider",
        async ({ request }) => {
          const body = (await request.json()) as {
            provider: Record<string, unknown>;
          };
          saved.push(body.provider);
          return HttpResponse.json({
            providers: [body.provider],
            current: null,
            mcpServers: [],
            skills: [],
          });
        },
      ),
      http.post(
        "http://tauri.local/switch_declarative_provider",
        async ({ request }) => {
          switched.push(await request.json());
          return HttpResponse.json({
            providers: saved,
            current: (saved[0] as { id: string }).id,
            mcpServers: [],
            skills: [],
          });
        },
      ),
    );
    wrap(<MoreAppsPage />);
    expect(await screen.findByText("Qwen Code")).toBeInTheDocument();
    expect(screen.getByText("~/.qwen/settings.json")).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "moreApps.addProvider" }),
    );
    fireEvent.change(screen.getByLabelText("moreApps.preset"), {
      target: { value: "0" },
    });
    const save = screen.getByRole("button", { name: "common.save" });
    expect(save).toBeDisabled(); // API key still missing
    fireEvent.change(screen.getByLabelText("moreApps.fields.apiKey *"), {
      target: { value: "sk-test" },
    });
    fireEvent.click(save);

    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]).toMatchObject({
      name: "ModelScope",
      values: {
        apiKey: "sk-test",
        baseUrl: "https://api-inference.modelscope.cn/v1",
        model: "Qwen/Qwen3-Coder-480B-A35B-Instruct",
      },
    });

    fireEvent.click(
      await screen.findByRole("button", { name: "moreApps.use" }),
    );
    await waitFor(() => expect(switched).toHaveLength(1));
    expect(await screen.findByText("moreApps.current")).toBeInTheDocument();
  });
});

describe("PL-05 plugin settings", () => {
  it("lists plugins with their declared paths and blocks invalid ones", async () => {
    const plugins: PluginInfo[] = [
      {
        id: "acme-cli",
        name: "Acme CLI",
        version: "1.0.0",
        description: null,
        file: "/home/u/.cc-switch/plugins/acme-cli.json",
        enabled: false,
        error: null,
        appId: "acme-cli",
        declaredPaths: ["~/.acme/config.json"],
        presetApps: ["claude"],
        signed: false,
        usageScripts: [],
      },
      {
        id: "broken",
        name: "broken",
        version: "",
        description: null,
        file: "/home/u/.cc-switch/plugins/broken.json",
        enabled: false,
        error: "plugin: expected value",
        appId: null,
        declaredPaths: [],
        presetApps: [],
        signed: false,
        usageScripts: [],
      },
    ];
    const toggles: unknown[] = [];
    server.use(
      http.post("http://tauri.local/list_plugins", () =>
        HttpResponse.json(plugins),
      ),
      http.post("http://tauri.local/get_plugins_dir", () =>
        HttpResponse.json("/home/u/.cc-switch/plugins"),
      ),
      http.post(
        "http://tauri.local/set_plugin_enabled",
        async ({ request }) => {
          toggles.push(await request.json());
          return HttpResponse.json([
            { ...plugins[0], enabled: true },
            plugins[1],
          ]);
        },
      ),
    );
    wrap(<PluginSettings />);
    expect(await screen.findByText("~/.acme/config.json")).toBeInTheDocument();
    const switches = screen.getAllByRole("switch");
    expect(switches[1]).toBeDisabled();
    fireEvent.click(switches[0]);
    await waitFor(() =>
      expect(toggles).toEqual([{ id: "acme-cli", enabled: true }]),
    );
  });
});

const signedPlugin: PluginInfo = {
  id: "acme-usage",
  name: "Acme Gateway usage",
  version: "1.0.0",
  description: null,
  file: "/home/u/.cc-switch/plugins/acme-usage/plugin.json",
  enabled: true,
  error: null,
  appId: null,
  declaredPaths: [],
  presetApps: [],
  signed: true,
  usageScripts: ["Acme Gateway balance"],
};

describe("CA-19 signed catalog plugins", () => {
  it("shows signed and unsigned plugins and reports a tampered download", async () => {
    const local: PluginInfo = {
      ...signedPlugin,
      id: "local",
      name: "Local plugin",
      file: "/home/u/.cc-switch/plugins/local.json",
      signed: false,
      usageScripts: [],
    };
    const entry: CatalogPluginInfo = {
      id: "acme-proxy",
      name: "Acme proxy presets",
      version: "2.0.0",
      url: "https://plugins.example.com/acme-proxy.json",
      installedVersion: null,
    };
    server.use(
      http.post("http://tauri.local/list_plugins", () =>
        HttpResponse.json([signedPlugin, local]),
      ),
      http.post("http://tauri.local/get_plugins_dir", () =>
        HttpResponse.json("/home/u/.cc-switch/plugins"),
      ),
      http.post("http://tauri.local/list_catalog_plugins", () =>
        HttpResponse.json([entry]),
      ),
    );
    const install = vi
      .spyOn(pluginsApi, "installFromCatalog")
      .mockRejectedValue(
        new CommandError(
          "plugin.signature_invalid",
          "Plugin signature verification failed",
        ),
      );
    wrap(<PluginSettings />);
    expect(
      await screen.findByText("settings.extensions.plugins.signed"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("settings.extensions.plugins.unsigned"),
    ).toBeInTheDocument();
    expect(await screen.findByText("Acme proxy presets")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.extensions.plugins.catalog.install",
      }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("common.error", {
        description: "settings.extensions.plugins.catalog.signatureInvalid",
      }),
    );
    expect(install).toHaveBeenCalledWith("acme-proxy");
    install.mockRestore();
  });
});

describe("CA-20 plugin usage-script templates", () => {
  it("lists templates of enabled plugins in the picker", async () => {
    const tpl: PluginUsageTemplate = {
      pluginId: "acme-usage",
      pluginName: "Acme Gateway usage",
      id: "acme-balance",
      name: "Acme Gateway balance",
      code: "({ request: { url: '{{baseUrl}}/b' }, extractor: (r) => r })",
      timeout: 10,
    };
    server.use(
      http.post("http://tauri.local/list_plugin_usage_templates", () =>
        HttpResponse.json([tpl]),
      ),
    );
    const picked: PluginUsageTemplate[] = [];
    wrap(
      <PluginTemplateButtons currentCode="" onSelect={(t) => picked.push(t)} />,
    );
    fireEvent.click(
      await screen.findByRole("button", { name: /Acme Gateway balance/ }),
    );
    expect(picked).toEqual([tpl]);
  });

  it("shows nothing when no plugin adds a template", async () => {
    server.use(
      http.post("http://tauri.local/list_plugin_usage_templates", () =>
        HttpResponse.json([]),
      ),
    );
    const { container } = wrap(
      <PluginTemplateButtons currentCode="" onSelect={() => undefined} />,
    );
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });
});

describe("CA-21 skills and prompt file of declarative apps", () => {
  it("syncs the selected skills into the app's skills folder", async () => {
    const sent: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_installed_skills", () =>
        HttpResponse.json([
          {
            id: "local:review",
            name: "review",
            directory: "review",
            apps: {},
            installedAt: 0,
          },
        ]),
      ),
      http.post(
        "http://tauri.local/set_declarative_skills",
        async ({ request }) => {
          sent.push(await request.json());
          return HttpResponse.json({ ...qwen.state, skills: ["review"] });
        },
      ),
    );
    const app: DeclarativeAppInfo = {
      ...qwen,
      spec: {
        ...qwen.spec,
        promptFile: "~/.qwen/QWEN.md",
        skillsDir: "~/.qwen/skills",
      },
    };
    const run = async (action: () => Promise<unknown>) => {
      await action();
    };
    wrap(<DeclarativeExtras app={app} run={run} />);
    expect(screen.getByText("moreApps.prompts.title")).toBeInTheDocument();
    fireEvent.click(await screen.findByRole("checkbox"));
    await waitFor(() =>
      expect(sent).toEqual([{ appId: "qwen-code", directories: ["review"] }]),
    );
  });
});
