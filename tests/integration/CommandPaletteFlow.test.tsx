import { Suspense } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { setSettings } from "../msw/state";
import { ThemeProvider } from "@/components/theme-provider";

vi.mock("@/components/providers/ProviderList", () => ({
  ProviderList: ({ providers, appId }: any) => (
    <div data-testid="provider-list" data-app={appId}>
      {Object.keys(providers).join(",")}
    </div>
  ),
}));

vi.mock("@/components/providers/AddProviderDialog", () => ({
  AddProviderDialog: ({ open, appId }: any) =>
    open ? <div data-testid="add-provider-dialog">{appId}</div> : null,
}));

vi.mock("@/components/UpdateBadge", () => ({
  UpdateBadge: () => null,
}));

beforeAll(() => {
  if (!Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = () => {};
  }
});

const renderApp = async () => {
  setSettings({ firstRunNoticeConfirmed: true });
  const { default: App } = await import("@/App");
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ThemeProvider>
        <Suspense fallback={null}>
          <App />
        </Suspense>
      </ThemeProvider>
    </QueryClientProvider>,
  );
};

/**
 * Keyboard-only flow through the command palette (CCS-725): no pointer
 * events, only key presses.
 */
describe("command palette keyboard flow", { timeout: 20000 }, () => {
  it("switches app, opens a view and adds a provider without the mouse", async () => {
    localStorage.removeItem("cc-switch-last-app");
    localStorage.removeItem("cc-switch-last-view");
    const user = userEvent.setup();
    await renderApp();
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    // Ctrl+K → "codex" → Enter switches the app.
    await user.keyboard("{Control>}k{/Control}");
    const input = await screen.findByRole("combobox");
    await waitFor(() => expect(input).toHaveFocus());
    await user.keyboard("palette.switchApp codex");
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(1));
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "codex-1",
      ),
    );
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();

    // Ctrl+K → add provider for the active app.
    await user.keyboard("{Control>}k{/Control}");
    await screen.findByRole("combobox");
    await user.keyboard("palette.addProvider");
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(1));
    await user.keyboard("{Enter}");
    expect(await screen.findByTestId("add-provider-dialog")).toHaveTextContent(
      "codex",
    );
  });

  it("opens a settings tab and the cheat sheet from the keyboard", async () => {
    localStorage.removeItem("cc-switch-last-view");
    const user = userEvent.setup();
    await renderApp();
    await screen.findByTestId("provider-list");

    await user.keyboard("{Control>}k{/Control}");
    await screen.findByRole("combobox");
    await user.keyboard("palette.openSettingsTab advanced");
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(1));
    await user.keyboard("{Enter}");
    await screen.findByRole(
      "tab",
      { name: "settings.tabAdvanced" },
      { timeout: 8000 },
    );
    await waitFor(() =>
      expect(
        screen.getByRole("tab", { name: "settings.tabAdvanced" }),
      ).toHaveAttribute("data-state", "active"),
    );

    // Escape back to the list, then "?" opens the shortcut cheat sheet.
    await user.keyboard("{Escape}");
    await screen.findByTestId("provider-list");
    (document.activeElement as HTMLElement | null)?.blur();
    await user.keyboard("?");
    expect(
      await screen.findByRole("dialog", { name: /shortcuts.title/ }),
    ).toBeInTheDocument();
    expect(screen.getByText("shortcuts.openPalette")).toBeInTheDocument();
  });
});
