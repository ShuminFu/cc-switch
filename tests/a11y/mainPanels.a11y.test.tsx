/**
 * UX-03: axe-core over the main panels of the real app shell (provider list,
 * settings, MCP, prompts, skills), reached through the command palette.
 * Fails on serious/critical violations; see docs/dev/accessibility.md.
 */
import { Suspense } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ThemeProvider } from "@/components/theme-provider";
import { UpdateProvider } from "@/contexts/UpdateContext";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  }),
  Toaster: () => null,
}));

window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;
window.matchMedia ??= ((query: string) => ({
  matches: false,
  media: query,
  onchange: null,
  addEventListener: () => undefined,
  removeEventListener: () => undefined,
  addListener: () => undefined,
  removeListener: () => undefined,
  dispatchEvent: () => false,
})) as unknown as typeof window.matchMedia;
class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver ??= RO as unknown as typeof ResizeObserver;
Element.prototype.scrollIntoView ??= () => undefined;

async function renderApp() {
  const { default: App } = await import("@/App");
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ThemeProvider>
        <UpdateProvider>
          <Suspense fallback={<div>loading</div>}>
            <App />
          </Suspense>
        </UpdateProvider>
      </ThemeProvider>
    </QueryClientProvider>,
  );
}

async function openViewFromPalette(view: string) {
  fireEvent.keyDown(window, { key: "k", ctrlKey: true });
  const input = await screen.findByRole("combobox");
  fireEvent.change(input, { target: { value: `view ${view}` } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
}

describe("UX-03 axe-core: main panels", () => {
  it("provider list, home overview, settings, MCP, prompts and skills have no serious violations", async () => {
    await renderApp();
    // Provider list with real cards.
    await screen.findByText("Claude Default", {}, { timeout: 5000 });
    await expectNoSeriousA11yViolations();

    for (const view of ["home", "settings", "mcp", "prompts", "skills"]) {
      await openViewFromPalette(view);
      await waitFor(() =>
        expect(localStorage.getItem("cc-switch-last-view")).toBe(view),
      );
      // Let lazy views and their queries settle.
      await waitFor(() => expect(screen.queryByText("loading")).toBeNull(), {
        timeout: 5000,
      });
      await new Promise((r) => setTimeout(r, 50));
      await expectNoSeriousA11yViolations();
    }
  }, 30_000);
});
