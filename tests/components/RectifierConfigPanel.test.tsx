import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { RectifierConfigPanel } from "@/components/settings/RectifierConfigPanel";
import type { OptimizerConfig, RectifierConfig } from "@/lib/api/settings";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-288: a failed config load must not leave switches that write the
 * hard-coded defaults over the saved settings.
 */

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// Saved values that differ from the placeholders the panel shows.
const savedRectifier: RectifierConfig = {
  enabled: true,
  requestThinkingSignature: false,
  requestThinkingBudget: true,
  requestMediaFallback: false,
  requestMediaHeuristic: true,
};
const savedOptimizer: OptimizerConfig = {
  enabled: true,
  thinkingOptimizer: false,
  cacheInjection: true,
};

// A string is the error message the command rejects with.
let rectifierReply: RectifierConfig | string;
let optimizerReply: OptimizerConfig | string;
let writes: Array<{ command: string; config: unknown }>;

const reply = (value: RectifierConfig | OptimizerConfig | string) =>
  typeof value === "string"
    ? HttpResponse.text(value, { status: 500 })
    : HttpResponse.json(value);

beforeEach(() => {
  rectifierReply = savedRectifier;
  optimizerReply = savedOptimizer;
  writes = [];
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_rectifier_config`, () =>
      reply(rectifierReply),
    ),
    http.post(`${TAURI_ENDPOINT}/get_optimizer_config`, () =>
      reply(optimizerReply),
    ),
    ...["set_rectifier_config", "set_optimizer_config"].map((command) =>
      http.post(`${TAURI_ENDPOINT}/${command}`, async ({ request }) => {
        const { config } = (await request.json()) as { config: unknown };
        writes.push({ command, config });
        return HttpResponse.json(true);
      }),
    ),
  );
});

const renderPanel = () => {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <RectifierConfigPanel />
    </QueryClientProvider>,
  );
  return userEvent.setup();
};

// Rectifier: enabled, thinking signature, thinking budget, media fallback,
// media heuristic. Optimizer: enabled, thinking optimizer, cache injection.
const rectifierSwitches = () => screen.getAllByRole("switch").slice(0, 5);
const optimizerSwitches = () => screen.getAllByRole("switch").slice(5);

describe("RectifierConfigPanel load failures (CCS-288)", () => {
  it("disables the rectifier switches and writes nothing until its config loads", async () => {
    rectifierReply = "database is locked";
    const user = renderPanel();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("settings.advanced.rectifier.loadFailed");
    expect(alert).toHaveTextContent("database is locked");
    for (const toggle of rectifierSwitches()) expect(toggle).toBeDisabled();
    expect(optimizerSwitches()[0]).toBeEnabled();

    await user.click(rectifierSwitches()[0]);
    expect(writes).toEqual([]);

    rectifierReply = savedRectifier;
    await user.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );

    await waitFor(() => expect(rectifierSwitches()[0]).toBeEnabled());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(rectifierSwitches()[1]).not.toBeChecked();

    await user.click(rectifierSwitches()[0]);
    await waitFor(() =>
      expect(writes).toEqual([
        {
          command: "set_rectifier_config",
          config: { ...savedRectifier, enabled: false },
        },
      ]),
    );
  });

  it("disables only the optimizer switches when only its config fails", async () => {
    optimizerReply = "optimizer config is unreadable";
    const user = renderPanel();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("settings.advanced.optimizer.loadFailed");
    expect(alert).toHaveTextContent("optimizer config is unreadable");
    for (const toggle of optimizerSwitches()) expect(toggle).toBeDisabled();
    expect(rectifierSwitches()[0]).toBeEnabled();

    await user.click(optimizerSwitches()[0]);
    expect(writes).toEqual([]);
  });
});

describe("RectifierConfigPanel save failures (CCS-288 follow-up)", () => {
  it.each([
    {
      name: "rectifier",
      command: "set_rectifier_config",
      switches: rectifierSwitches,
      savedMeanwhile: () => {
        rectifierReply = { ...savedRectifier, requestThinkingSignature: true };
      },
    },
    {
      name: "optimizer",
      command: "set_optimizer_config",
      switches: optimizerSwitches,
      savedMeanwhile: () => {
        optimizerReply = { ...savedOptimizer, thinkingOptimizer: true };
      },
    },
  ])(
    "reloads the saved $name config after a rejected save",
    async ({ command, switches, savedMeanwhile }) => {
      server.use(
        http.post(`${TAURI_ENDPOINT}/${command}`, () =>
          HttpResponse.text("disk full", { status: 500 }),
        ),
      );
      const user = renderPanel();
      await waitFor(() => expect(switches()[0]).toBeEnabled());
      expect(switches()[1]).not.toBeChecked();

      // Another change whose save went through meanwhile.
      savedMeanwhile();
      await user.click(switches()[0]);

      await waitFor(() => expect(switches()[1]).toBeChecked());
      expect(switches()[0]).toBeChecked();
      expect(toast.error).toHaveBeenCalled();
    },
  );
});
