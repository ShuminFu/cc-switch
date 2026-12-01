import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactElement } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { Provider, VisibleApps } from "@/types";
import {
  AppCommandPalette,
  type AppCommandPaletteProps,
} from "@/app/AppCommandPalette";
import { DEFAULT_VISIBLE_APPS } from "@/app/appState";

const setTakeoverForApp = vi.fn().mockResolvedValue(undefined);
const startProxyServer = vi.fn().mockResolvedValue(undefined);
let takeoverStatus: Record<string, boolean> = {};
let isRunning = true;
vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    isRunning,
    takeoverStatus,
    setTakeoverForApp,
    startProxyServer,
  }),
}));

const checkProvider = vi.fn();
vi.mock("@/hooks/useReachabilityCheck", () => ({
  useReachabilityCheck: () => ({ checkProvider, isChecking: () => false }),
}));

const setFailover = vi.fn();
vi.mock("@/lib/query/failover", () => ({
  useAutoFailoverEnabled: () => ({ data: false }),
  useSetAutoFailoverEnabled: () => ({ mutate: setFailover }),
}));

const applyProfile = vi.fn();
vi.mock("@/lib/query/profiles", () => ({
  useProfilesQuery: () => ({
    data: {
      profiles: [
        { id: "p1", name: "Work", corrupt: false },
        { id: "p2", name: "Home", corrupt: false },
      ],
      currentIds: { claude: "p1" },
    },
  }),
  useApplyProfileMutation: () => ({ mutate: applyProfile }),
}));

const codexProviders: Record<string, Provider> = {
  cx1: { id: "cx1", name: "Codex One", settingsConfig: {} },
  cx2: { id: "cx2", name: "Codex Two", settingsConfig: {} },
};
vi.mock("@/lib/query/queries", () => ({
  fetchProvidersData: async (app: string) =>
    app === "codex"
      ? { providers: codexProviders, currentProviderId: "cx1" }
      : { providers: {}, currentProviderId: "" },
}));

beforeAll(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

const claudeProviders: Record<string, Provider> = {
  a: { id: "a", name: "Alpha", settingsConfig: {} },
  b: { id: "b", name: "Beta", settingsConfig: {} },
};

const visibleApps: VisibleApps = {
  ...DEFAULT_VISIBLE_APPS,
  gemini: false,
};

function baseProps(
  overrides: Partial<AppCommandPaletteProps> = {},
): AppCommandPaletteProps {
  return {
    open: true,
    onOpenChange: vi.fn(),
    activeApp: "claude",
    visibleApps,
    currentView: "providers",
    hasSkillsSupport: true,
    hasSessionSupport: true,
    providers: claudeProviders,
    currentProviderId: "a",
    switchProvider: vi.fn(),
    enableLocalProxy: true,
    enableFailoverToggle: true,
    onNavigate: vi.fn(),
    onSwitchApp: vi.fn(),
    onOpenSettings: vi.fn(),
    onAddProvider: vi.fn(),
    onOpenShortcuts: vi.fn(),
    onOpenHermesWebUI: vi.fn(),
    ...overrides,
  };
}

function renderWithClient(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrap = (node: ReactElement) => (
    <QueryClientProvider client={client}>{node}</QueryClientProvider>
  );
  const utils = render(wrap(ui));
  return {
    ...utils,
    rerender: (node: ReactElement) => utils.rerender(wrap(node)),
  };
}

const option = (name: RegExp | string) => screen.getByRole("option", { name });

describe("AppCommandPalette (UX-F2)", () => {
  it("is a labelled, searchable dialog that runs the selected command and closes", () => {
    const props = baseProps();
    renderWithClient(<AppCommandPalette {...props} />);

    expect(screen.getByRole("dialog")).toBeInTheDocument();
    const input = screen.getByRole("combobox");
    expect(input).toHaveAccessibleName();
    expect(input).toHaveFocus();

    // 导航：视图、设置分区、其他可见应用（隐藏的 Gemini 不出现）
    expect(option(/skills\.manage/)).toBeInTheDocument();
    expect(
      screen.getAllByRole("option", {
        name: /commandPalette\.openSettingsTab/,
      }),
    ).toHaveLength(6);
    expect(
      screen.getAllByRole("option", { name: /commandPalette\.switchApp/ }),
    ).toHaveLength(6);

    fireEvent.click(option(/prompts\.manage/));
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
    expect(props.onNavigate).toHaveBeenCalledWith("prompts");
  });

  it("switches providers of the current app and tests the current one", () => {
    const props = baseProps();
    renderWithClient(<AppCommandPalette {...props} />);
    // 当前供应商不出现在切换列表里
    const switchOptions = screen.getAllByRole("option", {
      name: /commandPalette\.switchProvider/,
    });
    const claudeOptions = switchOptions.filter((el) =>
      el.textContent?.includes("apps.claude"),
    );
    expect(claudeOptions).toHaveLength(1);
    fireEvent.click(claudeOptions[0]);
    expect(props.switchProvider).toHaveBeenCalledWith(claudeProviders.b);

    fireEvent.click(option(/commandPalette\.testCurrent/));
    expect(checkProvider).toHaveBeenCalledWith("a", "Alpha");
  });

  it("toggles takeover and offers to start a stopped proxy", () => {
    takeoverStatus = { claude: true };
    isRunning = false;
    renderWithClient(<AppCommandPalette {...baseProps()} />);

    fireEvent.click(option(/commandPalette\.takeoverOff/));
    expect(setTakeoverForApp).toHaveBeenCalledWith({
      appType: "claude",
      enabled: false,
    });
    fireEvent.click(option(/proxy\.takeover\.startProxy/));
    expect(startProxyServer).toHaveBeenCalled();
    fireEvent.click(option(/commandPalette\.failoverOn/));
    expect(setFailover).toHaveBeenCalledWith({
      appType: "claude",
      enabled: true,
    });
    takeoverStatus = {};
    isRunning = true;
  });

  it("applies another project but not the current one", () => {
    renderWithClient(<AppCommandPalette {...baseProps()} />);
    const projects = screen.getAllByRole("option", {
      name: /commandPalette\.applyProject/,
    });
    expect(projects).toHaveLength(1);
    fireEvent.click(projects[0]);
    expect(applyProfile).toHaveBeenCalledWith({ id: "p2", scope: "claude" });
  });

  it("switches a provider of another app after moving to that app", async () => {
    const props = baseProps();
    const { rerender } = renderWithClient(<AppCommandPalette {...props} />);

    // Codex 列表异步加载；当前的 cx1 不列出
    await waitFor(() =>
      expect(
        screen.getAllByRole("option", {
          name: /commandPalette\.switchProvider/,
        }),
      ).toHaveLength(2),
    );
    const codexOption = screen
      .getAllByRole("option", { name: /commandPalette\.switchProvider/ })
      .find((el) => el.textContent?.includes("apps.codex"))!;
    fireEvent.click(codexOption);
    expect(props.onSwitchApp).toHaveBeenCalledWith("codex");
    expect(props.switchProvider).not.toHaveBeenCalled();

    const codexSwitch = vi.fn();
    rerender(
      <AppCommandPalette
        {...props}
        open={false}
        activeApp="codex"
        providers={codexProviders}
        currentProviderId="cx1"
        switchProvider={codexSwitch}
      />,
    );
    await waitFor(() =>
      expect(codexSwitch).toHaveBeenCalledWith(codexProviders.cx2),
    );
  });
});
