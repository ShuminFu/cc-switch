import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { MoreAppsPage } from "@/components/moreApps/MoreAppsPage";
import { PluginSettings } from "@/components/settings/extensions/PluginSettings";
import type { DeclarativeAppInfo, PluginInfo } from "@/lib/api/declarativeApps";
import { server } from "../msw/server";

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
  state: { providers: [], current: null, mcpServers: [] },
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
