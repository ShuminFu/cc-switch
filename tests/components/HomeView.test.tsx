/** AX-05: the home overview. */
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { HomeView } from "@/components/home/HomeView";
import { server } from "../msw/server";
import { HOME_OVERVIEW_FIXTURE } from "../msw/handlers";
import { createTestQueryClient } from "../utils/testQueryClient";
import { expectNoSeriousA11yViolations } from "../utils/axe";

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => ({
    hasUpdate: true,
    updateInfo: { availableVersion: "9.9.9" },
  }),
}));

const BUSY_OVERVIEW = {
  ...HOME_OVERVIEW_FIXTURE,
  proxy: {
    ...HOME_OVERVIEW_FIXTURE.proxy,
    running: true,
    totalRequests: 1234,
    successRate: 98.5,
    alerts: [
      {
        app: "claude",
        providerId: "claude-2",
        providerName: "Backup Relay",
        state: "open",
      },
    ],
  },
  todaySpendUsd: 3.5,
  budgets: [
    {
      budget: {
        id: "daily",
        name: "Daily",
        scope: "global",
        period: "daily",
        amountUsd: 5,
        action: "notify",
      },
      spentUsd: 3.5,
      remainingUsd: 1.5,
      percent: 70,
      periodKey: "2026-12-01",
      exceeded: false,
    },
  ],
  drifts: [{ app: "codex", path: "/h/.codex/config.toml", deleted: false }],
};

function renderHome() {
  const navigate = vi.fn();
  const openSettings = vi.fn();
  const switchApp = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <HomeView
        visibleApps={{
          claude: true,
          "claude-desktop": true,
          codex: true,
          gemini: true,
          grokbuild: true,
          opencode: true,
          openclaw: true,
          hermes: true,
        }}
        navigate={navigate}
        openSettings={openSettings}
        switchApp={switchApp}
      />
    </QueryClientProvider>,
  );
  return { navigate, openSettings, switchApp };
}

describe("AX-05 home overview", () => {
  it("loads with one batched query and every card links to its view", async () => {
    server.use(
      http.post("http://tauri.local/get_home_overview", () =>
        HttpResponse.json(BUSY_OVERVIEW),
      ),
    );
    const commands: string[] = [];
    const onRequest = ({ request }: { request: Request }) => {
      const url = new URL(request.url);
      if (url.host === "tauri.local") commands.push(url.pathname.slice(1));
    };
    server.events.on("request:start", onRequest);
    const { navigate, openSettings, switchApp } = renderHome();

    const claude = await screen.findByTestId("home-app-claude");
    expect(claude.textContent).toContain("Claude Default");
    expect(screen.getByTestId("home-app-opencode").textContent).toContain(
      "home.providerCount",
    );
    server.events.removeListener("request:start", onRequest);
    expect(commands).toEqual(["get_home_overview"]);

    fireEvent.click(claude);
    expect(switchApp).toHaveBeenCalledWith("claude");
    expect(navigate).toHaveBeenCalledWith("providers");

    const card = (id: string) => screen.getByTestId(id);
    const open = (id: string) =>
      fireEvent.click(within(card(id)).getAllByRole("button")[0]);

    expect(card("home-card-proxy").textContent).toContain("home.breakerAlert");
    open("home-card-proxy");
    expect(openSettings).toHaveBeenLastCalledWith("proxy");

    expect(
      within(card("home-card-spend")).getByRole("progressbar", {
        name: "Daily",
      }),
    ).toHaveAttribute("aria-valuenow", "70");
    open("home-card-spend");
    expect(openSettings).toHaveBeenLastCalledWith("usage");

    switchApp.mockClear();
    open("home-card-drift");
    expect(switchApp).toHaveBeenCalledWith("codex");
    expect(navigate).toHaveBeenLastCalledWith("providers");

    open("home-card-update");
    expect(openSettings).toHaveBeenLastCalledWith("about");

    await expectNoSeriousA11yViolations();
  });

  it("shows a quiet state when nothing needs attention", async () => {
    renderHome();
    await waitFor(() =>
      expect(screen.getByTestId("home-card-proxy").textContent).toContain(
        "home.proxyStopped",
      ),
    );
    expect(screen.getByText("home.noBudgets")).toBeInTheDocument();
    expect(screen.queryByTestId("home-card-drift")).toBeNull();
    await expectNoSeriousA11yViolations();
  });
});
