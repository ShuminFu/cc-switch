import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { DirectorySettings } from "@/components/settings/DirectorySettings";
import type { AppConfigDirInfo } from "@/lib/api/settings";
import { server } from "../msw/server";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { path?: string }) =>
      options?.path ? `${key}:${options.path}` : key,
  }),
}));

const resolvedDirs = {
  appConfig: "/home/u/.cc-switch",
  claude: "/home/u/.claude",
  codex: "/home/u/.codex",
  gemini: "/home/u/.gemini",
  grokbuild: "/home/u/.grok",
  opencode: "/home/u/.config/opencode",
  openclaw: "/home/u/.openclaw",
  hermes: "/home/u/.hermes",
};

const renderWithInfo = (info: AppConfigDirInfo) => {
  server.use(
    http.post("http://tauri.local/get_app_config_dir_info", () =>
      HttpResponse.json(info),
    ),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <DirectorySettings
        appConfigDir={info.configured ?? undefined}
        resolvedDirs={resolvedDirs}
        onAppConfigChange={() => {}}
        onBrowseAppConfig={async () => {}}
        onResetAppConfig={async () => {}}
        onDirectoryChange={() => {}}
        onBrowseDirectory={async () => {}}
        onResetDirectory={async () => {}}
      />
    </QueryClientProvider>,
  );
};

describe("DirectorySettings app config dir info (CCS-293)", () => {
  it("shows the folder in use and that a restart is pending", async () => {
    renderWithInfo({
      configured: "/Volumes/Sync/cc-switch",
      effective: "/home/u/.cc-switch",
      exists: true,
      requiresRestart: true,
    });

    expect(
      await screen.findByText("settings.appConfigDirInUse:/home/u/.cc-switch"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("settings.appConfigDirRestartHint"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText(/settings\.appConfigDirMissingHint/),
    ).not.toBeInTheDocument();
  });

  it("explains a saved folder that is missing without asking for a restart", async () => {
    renderWithInfo({
      configured: "/Volumes/Sync/cc-switch",
      effective: "/home/u/.cc-switch",
      exists: false,
      requiresRestart: false,
    });

    expect(
      await screen.findByText(
        "settings.appConfigDirMissingHint:/Volumes/Sync/cc-switch",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText("settings.appConfigDirInUse:/home/u/.cc-switch"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("settings.appConfigDirRestartHint"),
    ).not.toBeInTheDocument();
  });
});
