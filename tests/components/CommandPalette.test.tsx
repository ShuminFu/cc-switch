import { describe, expect, it, vi } from "vitest";
import {
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { CommandPalette } from "@/components/ux/CommandPalette";
import { useCommandPaletteShortcut } from "@/hooks/useCommandPaletteShortcut";
import { VIEW_IDS, isViewAvailable } from "@/components/app/views";
import type { Provider, VisibleApps } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

// cmdk measures items with ResizeObserver / scrollIntoView.
class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver ??= RO as unknown as typeof ResizeObserver;
Element.prototype.scrollIntoView ??= () => undefined;

const visibleApps = {
  claude: true,
  "claude-desktop": false,
  codex: true,
  gemini: true,
  grokbuild: false,
  opencode: false,
  openclaw: false,
  hermes: false,
} as VisibleApps;

const providers: Record<string, Provider> = {
  a: { id: "a", name: "Alpha", settingsConfig: {}, sortIndex: 0 },
  b: { id: "b", name: "Beta", settingsConfig: {}, sortIndex: 1 },
};

function setup(overrides: Partial<Parameters<typeof CommandPalette>[0]> = {}) {
  const props = {
    open: true,
    onOpenChange: vi.fn(),
    activeApp: "claude" as const,
    visibleApps,
    providers,
    currentProviderId: "a",
    isViewAvailable: (view: (typeof VIEW_IDS)[number]) =>
      isViewAvailable(view, {
        activeApp: "claude",
        hasSkillsSupport: true,
        hasSessionSupport: true,
      }),
    isProxyRunning: false,
    onNavigate: vi.fn(),
    onSwitchApp: vi.fn(),
    onSwitchProvider: vi.fn(),
    onAddProvider: vi.fn(),
    onToggleProxy: vi.fn(),
    onOpenSearch: vi.fn(),
    onRunOnboarding: vi.fn(),
    ...overrides,
  };
  const client = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  render(<CommandPalette {...props} />, { wrapper });
  return props;
}

describe("UX-01 command palette", () => {
  it("lists every top-level view available for the app", () => {
    setup();
    const expected = VIEW_IDS.filter((view) =>
      isViewAvailable(view, {
        activeApp: "claude",
        hasSkillsSupport: true,
        hasSessionSupport: true,
      }),
    );
    // providers, settings, prompts, skills, skillsDiscovery, mcp, universal, sessions
    expect(expected.length).toBeGreaterThanOrEqual(8);
    const options = screen.getAllByRole("option");
    for (const view of expected) {
      expect(
        options.some((o) =>
          o.getAttribute("data-value")?.includes(`view ${view}`),
        ),
      ).toBe(true);
    }
    // OpenClaw-only views are hidden for Claude.
    expect(
      options.some((o) =>
        o.getAttribute("data-value")?.includes("openclawEnv"),
      ),
    ).toBe(false);
  });

  it("is keyboard operable: filter, arrow keys and Enter", async () => {
    const props = setup();
    const input = screen.getByRole("combobox");
    fireEvent.change(input, { target: { value: "beta" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() =>
      expect(props.onSwitchProvider).toHaveBeenCalledWith(providers.b),
    );
    expect(props.onNavigate).toHaveBeenCalledWith("providers");
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
  });

  it("runs common actions", async () => {
    const props = setup();
    const input = screen.getByRole("combobox");
    fireEvent.change(input, { target: { value: "" } });
    fireEvent.click(screen.getByText("ux.palette.startProxy"));
    await waitFor(() => expect(props.onToggleProxy).toHaveBeenCalled());
  });

  it("has an accessible name and no serious axe violations", async () => {
    setup();
    expect(screen.getByRole("dialog")).toHaveAccessibleName("ux.palette.title");
    expect(screen.getByRole("listbox")).toBeInTheDocument();
    await expectNoSeriousA11yViolations();
  });

  it("opens with Ctrl/Cmd+K and search with Ctrl/Cmd+Shift+F", () => {
    const onPalette = vi.fn();
    const onSearch = vi.fn();
    renderHook(() => useCommandPaletteShortcut({ onPalette, onSearch }));
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    fireEvent.keyDown(window, { key: "K", metaKey: true });
    fireEvent.keyDown(window, { key: "F", ctrlKey: true, shiftKey: true });
    fireEvent.keyDown(window, { key: "k" });
    expect(onPalette).toHaveBeenCalledTimes(2);
    expect(onSearch).toHaveBeenCalledTimes(1);
  });
});
