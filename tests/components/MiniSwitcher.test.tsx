import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { ThemeProvider } from "@/components/theme-provider";
import type { QuickSwitchApp } from "@/lib/api/quickSwitch";

const api = vi.hoisted(() => ({
  getEntries: vi.fn(),
  switchProvider: vi.fn(),
  setPinned: vi.fn(),
  applyProfileToAllApps: vi.fn(),
  hideWindow: vi.fn(),
  listProfiles: vi.fn(),
  getProxyStatus: vi.fn(),
  startProxyServer: vi.fn(),
  stopProxyWithRestore: vi.fn(),
  undoSwitch: vi.fn(),
}));

vi.mock("@/lib/undoSwitch", () => ({
  undoSwitch: (...a: unknown[]) => api.undoSwitch(...a),
}));

vi.mock("@/lib/api/quickSwitch", () => ({
  quickSwitchApi: {
    getEntries: () => api.getEntries(),
    switchProvider: (...a: unknown[]) => api.switchProvider(...a),
    setPinned: (...a: unknown[]) => api.setPinned(...a),
    applyProfileToAllApps: (...a: unknown[]) => api.applyProfileToAllApps(...a),
    hideWindow: () => api.hideWindow(),
  },
}));
vi.mock("@/lib/api/profiles", () => ({
  profilesApi: { list: () => api.listProfiles() },
}));
vi.mock("@/lib/api/proxy", () => ({
  proxyApi: {
    getProxyStatus: () => api.getProxyStatus(),
    startProxyServer: () => api.startProxyServer(),
    stopProxyWithRestore: () => api.stopProxyWithRestore(),
  },
}));

import { MiniSwitcher } from "@/components/miniSwitcher/MiniSwitcher";
import { MiniSwitcherRoot } from "@/components/miniSwitcher/MiniSwitcherRoot";

const ENTRIES: QuickSwitchApp[] = [
  {
    appType: "claude",
    entries: [
      {
        appType: "claude",
        providerId: "pinned-one",
        name: "Pinned One",
        isCurrent: false,
        section: "pinned",
        pinned: true,
        health: "down",
      },
      {
        appType: "claude",
        providerId: "recent-one",
        name: "Recent One",
        isCurrent: true,
        section: "recent",
        pinned: false,
        health: "healthy",
      },
      {
        appType: "claude",
        providerId: "other",
        name: "Other",
        isCurrent: false,
        section: "other",
        pinned: false,
        health: "degraded",
      },
    ],
  },
];

function renderSwitcher() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MiniSwitcher />
    </QueryClientProvider>,
  );
}

beforeAll(() => {
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

describe("mini switcher window (CCS-729)", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.getEntries.mockResolvedValue(ENTRIES);
    api.listProfiles.mockResolvedValue({
      profiles: [
        {
          id: "work",
          name: "Work",
          payload: { providers: {}, mcp: {}, skills: {}, prompts: {} },
        },
      ],
      currentIds: { claude: null, claudeDesktop: null, codex: null },
    });
    api.getProxyStatus.mockResolvedValue({ running: false });
    api.hideWindow.mockResolvedValue(undefined);
    api.switchProvider.mockResolvedValue(undefined);
    api.setPinned.mockResolvedValue([]);
    api.applyProfileToAllApps.mockResolvedValue([]);
    api.startProxyServer.mockResolvedValue({});
  });

  it("lists pinned and recent providers first with health dots", async () => {
    renderSwitcher();
    const first = await screen.findByTestId("mini-entry-claude-pinned-one");
    const items = screen.getAllByTestId(/^mini-entry-/);
    expect(items.map((i) => i.getAttribute("data-section"))).toEqual([
      "pinned",
      "recent",
      "other",
    ]);
    expect(
      within(first).getByRole("img", {
        name: "miniSwitcher.health.down",
      }),
    ).toBeInTheDocument();
  });

  it("switches the selected provider and hides the window", async () => {
    renderSwitcher();
    const item = await screen.findByTestId("mini-entry-claude-other");
    await act(async () => {
      fireEvent.click(item);
    });
    expect(api.switchProvider).toHaveBeenCalledWith("claude", "other");
    expect(api.hideWindow).toHaveBeenCalled();
  });

  // CCS-1305: the mini switcher undoes the latest switch.
  it("undoes the latest switch and hides the window", async () => {
    api.undoSwitch.mockResolvedValue(null);
    renderSwitcher();
    const item = await screen.findByTestId("mini-undo-last-switch");
    await act(async () => {
      fireEvent.click(item);
    });
    expect(api.undoSwitch).toHaveBeenCalledTimes(1);
    expect(api.hideWindow).toHaveBeenCalled();
  });

  it("pins the highlighted provider with Ctrl+P, without switching (CCS-1321)", async () => {
    renderSwitcher();
    await screen.findByTestId("mini-entry-claude-other");
    const input = screen.getByRole("combobox");
    // Home highlights pinned-one; move to "other".
    fireEvent.keyDown(input, { key: "Home" });
    fireEvent.keyDown(input, { key: "ArrowDown" });
    fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(screen.getByTestId("mini-entry-claude-other")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await act(async () => {
      fireEvent.keyDown(input, { key: "p", ctrlKey: true });
    });
    expect(api.setPinned).toHaveBeenCalledWith("claude", "other", true);
    expect(api.switchProvider).not.toHaveBeenCalled();

    // Cmd+P on the pinned entry unpins it.
    fireEvent.keyDown(input, { key: "Home" });
    await act(async () => {
      fireEvent.keyDown(input, { key: "p", metaKey: true });
    });
    expect(api.setPinned).toHaveBeenCalledWith("claude", "pinned-one", false);
  });

  it("shows the pinned state as text and has no nested controls (CCS-1321)", async () => {
    renderSwitcher();
    const pinned = await screen.findByTestId("mini-entry-claude-pinned-one");
    expect(within(pinned).getByText("miniSwitcher.pinned")).toBeVisible();
    for (const option of screen.getAllByRole("option")) {
      expect(within(option).queryByRole("button")).toBeNull();
    }
    expect(screen.getByText("miniSwitcher.pinHint")).toBeInTheDocument();
  });

  it("keeps the window open and shows an alert when the switch fails (CCS-1032)", async () => {
    api.switchProvider.mockRejectedValue(new Error("config locked"));
    renderSwitcher();
    const item = await screen.findByTestId("mini-entry-claude-other");
    await act(async () => {
      fireEvent.click(item);
    });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "miniSwitcher.actionFailed",
    );
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("applies a profile to all apps and toggles the proxy", async () => {
    renderSwitcher();
    const profile = await screen.findByText("miniSwitcher.applyProfile");
    await act(async () => {
      fireEvent.click(profile);
    });
    expect(api.applyProfileToAllApps).toHaveBeenCalledWith("work");

    await act(async () => {
      fireEvent.click(screen.getByText("palette.startProxy"));
    });
    expect(api.startProxyServer).toHaveBeenCalled();
  });

  it("hides on Escape", async () => {
    renderSwitcher();
    await screen.findByTestId("mini-entry-claude-other");
    await act(async () => {
      fireEvent.keyDown(window, { key: "Escape" });
    });
    expect(api.hideWindow).toHaveBeenCalled();
  });
});

describe("mini switcher root (CCS-1032/1033)", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.getEntries.mockResolvedValue(ENTRIES);
    api.listProfiles.mockResolvedValue({ profiles: [], currentIds: {} });
    api.getProxyStatus.mockResolvedValue({ running: false });
  });
  afterEach(async () => {
    await i18n.changeLanguage("zh");
    document.documentElement.classList.remove("dark", "light");
  });

  function renderRoot() {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    return render(
      <QueryClientProvider client={client}>
        <ThemeProvider defaultTheme="light">
          <MiniSwitcherRoot />
        </ThemeProvider>
      </QueryClientProvider>,
    );
  }

  it("follows a language change made in the main window", async () => {
    i18n.addResourceBundle(
      "ja",
      "translation",
      { palette: { startProxy: "プロキシを起動" } },
      true,
      true,
    );
    renderRoot();
    expect(await screen.findByText("palette.startProxy")).toBeInTheDocument();

    await act(async () => {
      window.dispatchEvent(
        new StorageEvent("storage", { key: "language", newValue: "ja" }),
      );
    });
    expect(await screen.findByText("プロキシを起動")).toBeInTheDocument();
  });

  it("follows a theme change made in the main window", async () => {
    renderRoot();
    await screen.findByTestId("mini-entry-claude-other");
    expect(document.documentElement).toHaveClass("light");
    await act(async () => {
      window.dispatchEvent(
        new StorageEvent("storage", {
          key: "cc-switch-theme",
          newValue: "dark",
        }),
      );
    });
    expect(document.documentElement).toHaveClass("dark");
  });

  it("catches a render error in an error boundary", async () => {
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => {});
    api.getEntries.mockResolvedValue([
      { appType: "claude", entries: null },
    ] as unknown as QuickSwitchApp[]);
    renderRoot();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "errorBoundary.appTitle",
    );
    consoleError.mockRestore();
  });
});
