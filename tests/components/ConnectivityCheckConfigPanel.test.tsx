import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  ConnectivityCheckConfigPanel,
  parseBoundedInt,
  TIMEOUT_SECS_BOUNDS,
  MAX_RETRIES_BOUNDS,
  DEGRADED_THRESHOLD_MS_BOUNDS,
} from "@/components/usage/ConnectivityCheckConfigPanel";

const getStreamCheckConfigMock = vi.fn();
const saveStreamCheckConfigMock = vi.fn();

vi.mock("@/lib/api/connectivity-check", () => ({
  getStreamCheckConfig: () => getStreamCheckConfigMock(),
  saveStreamCheckConfig: (config: unknown) => saveStreamCheckConfigMock(config),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? key,
  }),
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

describe("parseBoundedInt", () => {
  it("clamps to the bounds and falls back to the default for empty input", () => {
    expect(parseBoundedInt("0", 8, TIMEOUT_SECS_BOUNDS)).toBe(2);
    expect(parseBoundedInt("999", 8, TIMEOUT_SECS_BOUNDS)).toBe(60);
    expect(parseBoundedInt("1000", 1, MAX_RETRIES_BOUNDS)).toBe(5);
    expect(parseBoundedInt("-3", 1, MAX_RETRIES_BOUNDS)).toBe(0);
    expect(parseBoundedInt("0", 6000, DEGRADED_THRESHOLD_MS_BOUNDS)).toBe(1000);
    expect(parseBoundedInt("", 8, TIMEOUT_SECS_BOUNDS)).toBe(8);
    expect(parseBoundedInt("abc", 1, MAX_RETRIES_BOUNDS)).toBe(1);
    expect(parseBoundedInt("15", 8, TIMEOUT_SECS_BOUNDS)).toBe(15);
  });
});

describe("ConnectivityCheckConfigPanel", () => {
  beforeEach(() => {
    getStreamCheckConfigMock.mockResolvedValue({
      timeoutSecs: 8,
      maxRetries: 1,
      degradedThresholdMs: 6000,
    });
    saveStreamCheckConfigMock.mockResolvedValue(undefined);
  });

  it("clamps typed out-of-range values before saving and shows the stored values", async () => {
    render(<ConnectivityCheckConfigPanel />);

    const timeout = (await screen.findByLabelText(
      "streamCheck.timeout",
    )) as HTMLInputElement;
    const retries = screen.getByLabelText(
      "streamCheck.maxRetries",
    ) as HTMLInputElement;
    const threshold = screen.getByLabelText(
      "streamCheck.degradedThreshold",
    ) as HTMLInputElement;

    fireEvent.change(timeout, { target: { value: "0" } });
    fireEvent.change(retries, { target: { value: "1000" } });
    fireEvent.change(threshold, { target: { value: "0" } });
    fireEvent.click(screen.getByRole("button", { name: /common.save/ }));

    await waitFor(() => expect(saveStreamCheckConfigMock).toHaveBeenCalled());
    expect(saveStreamCheckConfigMock).toHaveBeenCalledWith({
      timeoutSecs: 2,
      maxRetries: 5,
      degradedThresholdMs: 1000,
    });

    await waitFor(() => expect(timeout.value).toBe("2"));
    expect(retries.value).toBe("5");
    expect(threshold.value).toBe("1000");
  });

  it("saves in-range values unchanged", async () => {
    render(<ConnectivityCheckConfigPanel />);

    const timeout = (await screen.findByLabelText(
      "streamCheck.timeout",
    )) as HTMLInputElement;
    fireEvent.change(timeout, { target: { value: "15" } });
    fireEvent.click(screen.getByRole("button", { name: /common.save/ }));

    await waitFor(() =>
      expect(saveStreamCheckConfigMock).toHaveBeenCalledWith({
        timeoutSecs: 15,
        maxRetries: 1,
        degradedThresholdMs: 6000,
      }),
    );
    expect(timeout.value).toBe("15");
  });
});
