import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { LogConfigPanel } from "@/components/settings/LogConfigPanel";
import type { LogConfig } from "@/lib/api/settings";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const saved: LogConfig = { enabled: true, level: "debug" };
// A string is the error message the command rejects with.
let loadReply: LogConfig | string;
let writes: unknown[];

beforeEach(() => {
  loadReply = "log config row is corrupt";
  writes = [];
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_log_config`, () =>
      typeof loadReply === "string"
        ? HttpResponse.text(loadReply, { status: 500 })
        : HttpResponse.json(loadReply),
    ),
    http.post(`${TAURI_ENDPOINT}/set_log_config`, async ({ request }) => {
      writes.push(((await request.json()) as { config: unknown }).config);
      return HttpResponse.json(true);
    }),
  );
});

describe("LogConfigPanel load failures (CCS-288)", () => {
  it("disables the controls and writes nothing until the config loads", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <LogConfigPanel />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("settings.advanced.logConfig.loadFailed");
    expect(alert).toHaveTextContent("log config row is corrupt");
    expect(screen.getByRole("switch")).toBeDisabled();
    expect(screen.getByRole("combobox")).toBeDisabled();

    await user.click(screen.getByRole("switch"));
    expect(writes).toEqual([]);

    loadReply = saved;
    await user.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );
    await waitFor(() => expect(screen.getByRole("switch")).toBeEnabled());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    await user.click(screen.getByRole("switch"));
    await waitFor(() =>
      expect(writes).toEqual([{ enabled: false, level: "debug" }]),
    );
  });
});

describe("LogConfigPanel save failures (CCS-288 follow-up)", () => {
  it("reloads the saved config after a rejected save", async () => {
    loadReply = saved;
    server.use(
      http.post(`${TAURI_ENDPOINT}/set_log_config`, () =>
        HttpResponse.text("disk full", { status: 500 }),
      ),
    );
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <LogConfigPanel />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    await waitFor(() => expect(screen.getByRole("switch")).toBeEnabled());
    expect(screen.getByRole("combobox")).toHaveTextContent(
      "settings.advanced.logConfig.levels.debug",
    );

    // Another change whose save went through meanwhile.
    loadReply = { enabled: true, level: "warn" };
    await user.click(screen.getByRole("switch"));

    await waitFor(() =>
      expect(screen.getByRole("combobox")).toHaveTextContent(
        "settings.advanced.logConfig.levels.warn",
      ),
    );
    expect(screen.getByRole("switch")).toBeChecked();
    expect(toast.error).toHaveBeenCalled();
  });
});
