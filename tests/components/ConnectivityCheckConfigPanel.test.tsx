import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ConnectivityCheckConfigPanel } from "@/components/usage/ConnectivityCheckConfigPanel";

const api = vi.hoisted(() => ({
  getStreamCheckConfig: vi.fn(),
  saveStreamCheckConfig: vi.fn(),
}));

vi.mock("@/lib/api/connectivity-check", () => ({
  getStreamCheckConfig: () => api.getStreamCheckConfig(),
  saveStreamCheckConfig: (config: unknown) => api.saveStreamCheckConfig(config),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const FIELDS = {
  timeoutSecs: "streamCheck.timeout",
  maxRetries: "streamCheck.maxRetries",
  degradedThresholdMs: "streamCheck.degradedThreshold",
} as const;

type Field = keyof typeof FIELDS;

const renderPanel = async () => {
  render(<ConnectivityCheckConfigPanel />);
  await screen.findByLabelText(FIELDS.timeoutSecs);
};

const saveWith = (field: Field, value: string) => {
  fireEvent.change(screen.getByLabelText(FIELDS[field]), {
    target: { value },
  });
  fireEvent.click(screen.getByRole("button", { name: "common.save" }));
};

describe("ConnectivityCheckConfigPanel ranges (CCS-284)", () => {
  beforeEach(() => {
    api.getStreamCheckConfig.mockReset().mockResolvedValue({
      timeoutSecs: 8,
      maxRetries: 1,
      degradedThresholdMs: 6000,
    });
    api.saveStreamCheckConfig.mockReset().mockResolvedValue(undefined);
  });

  it.each([
    ["timeoutSecs", "0"],
    ["timeoutSecs", "1"],
    ["timeoutSecs", "61"],
    ["maxRetries", "-1"],
    ["maxRetries", "6"],
    ["degradedThresholdMs", "999"],
    ["degradedThresholdMs", "30001"],
    // Non-integers are rejected, not truncated (CCS-284 follow-up)
    ["timeoutSecs", "8.5"],
    ["maxRetries", "2.5"],
    ["degradedThresholdMs", "6000.5"],
  ] as const)("rejects %s = %s without saving", async (field, value) => {
    await renderPanel();

    saveWith(field, value);

    expect(toast.error).toHaveBeenCalledWith("streamCheck.validationFailed");
    expect(api.saveStreamCheckConfig).not.toHaveBeenCalled();
  });

  it.each([
    ["timeoutSecs", "2", 2],
    ["timeoutSecs", "60", 60],
    ["maxRetries", "0", 0],
    ["maxRetries", "5", 5],
    ["degradedThresholdMs", "1000", 1000],
    ["degradedThresholdMs", "30000", 30000],
  ] as const)("saves %s = %s", async (field, value, expected) => {
    await renderPanel();

    saveWith(field, value);

    await waitFor(() =>
      expect(api.saveStreamCheckConfig).toHaveBeenCalledWith({
        timeoutSecs: 8,
        maxRetries: 1,
        degradedThresholdMs: 6000,
        [field]: expected,
      }),
    );
    expect(toast.error).not.toHaveBeenCalled();
  });
});
