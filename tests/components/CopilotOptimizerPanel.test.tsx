import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CopilotOptimizerConfig } from "@/lib/api/settings";

const api = vi.hoisted(() => ({
  getCopilotOptimizerConfig: vi.fn(),
  setCopilotOptimizerConfig: vi.fn(),
}));
vi.mock("@/lib/api/settings", () => ({ settingsApi: api }));
const toastMock = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

import { CopilotOptimizerPanel } from "@/components/settings/CopilotOptimizerPanel";

const base: CopilotOptimizerConfig = {
  enabled: true,
  requestClassification: true,
  toolResultMerging: false,
  compactDetection: true,
  deterministicRequestId: true,
  subagentDetection: true,
  warmupDowngrade: true,
  warmupModel: "gpt-4o-mini",
  stripThinking: false,
};

describe("CopilotOptimizerPanel (FEAT-06)", () => {
  beforeEach(() => {
    api.getCopilotOptimizerConfig.mockResolvedValue({ ...base });
    api.setCopilotOptimizerConfig.mockResolvedValue(true);
  });

  it("renders the loaded config and saves a toggled option", async () => {
    render(<CopilotOptimizerPanel />);
    const merging = await screen.findByRole("switch", {
      name: "settings.copilotOptimizer.toolResultMerging",
    });
    expect(merging).not.toBeChecked();
    fireEvent.click(merging);
    await waitFor(() =>
      expect(api.setCopilotOptimizerConfig).toHaveBeenCalledWith({
        ...base,
        toolResultMerging: true,
      }),
    );
    expect(merging).toBeChecked();
  });

  it("disables the individual options while the optimizer is off", async () => {
    api.getCopilotOptimizerConfig.mockResolvedValue({
      ...base,
      enabled: false,
    });
    render(<CopilotOptimizerPanel />);
    expect(
      await screen.findByRole("switch", {
        name: "settings.copilotOptimizer.stripThinking",
      }),
    ).toBeDisabled();
    expect(
      screen.getByLabelText("settings.copilotOptimizer.warmupModel"),
    ).toBeDisabled();
  });

  it("reverts and toasts when saving fails", async () => {
    api.setCopilotOptimizerConfig.mockRejectedValue(new Error("db locked"));
    render(<CopilotOptimizerPanel />);
    const master = await screen.findByRole("switch", {
      name: "settings.copilotOptimizer.enabled",
    });
    fireEvent.click(master);
    await waitFor(() => expect(toastMock.error).toHaveBeenCalled());
    expect(master).toBeChecked();
  });

  it("saves a changed warm-up model on blur", async () => {
    render(<CopilotOptimizerPanel />);
    const input = await screen.findByLabelText(
      "settings.copilotOptimizer.warmupModel",
    );
    fireEvent.change(input, { target: { value: " claude-haiku " } });
    fireEvent.blur(input);
    await waitFor(() =>
      expect(api.setCopilotOptimizerConfig).toHaveBeenCalledWith({
        ...base,
        warmupModel: "claude-haiku",
      }),
    );
  });
});
