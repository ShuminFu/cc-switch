import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ConnectivityCheckConfigPanel } from "@/components/usage/ConnectivityCheckConfigPanel";

const api = vi.hoisted(() => ({
  getStreamCheckConfig: vi.fn(),
  saveStreamCheckConfig: vi.fn(),
}));
vi.mock("@/lib/api/connectivity-check", () => api);

const field = (label: string) => screen.getByLabelText(label);

async function renderLoaded() {
  const view = render(<ConnectivityCheckConfigPanel />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
  return view;
}

describe("ConnectivityCheckConfigPanel (UX-08)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    api.getStreamCheckConfig.mockResolvedValue({
      timeoutSecs: 10,
      maxRetries: 2,
      degradedThresholdMs: 5000,
    });
    api.saveStreamCheckConfig.mockResolvedValue(undefined);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("has no Save button and auto-saves edits after a debounce", async () => {
    await renderLoaded();
    expect(field("streamCheck.timeout")).toHaveValue(10);
    expect(screen.queryByRole("button", { name: /common\.save/ })).toBeNull();

    fireEvent.change(field("streamCheck.timeout"), {
      target: { value: "20" },
    });
    fireEvent.change(field("streamCheck.maxRetries"), {
      target: { value: "3" },
    });
    expect(api.saveStreamCheckConfig).not.toHaveBeenCalled();
    expect(screen.getByRole("status")).toHaveTextContent("common.saving");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(api.saveStreamCheckConfig).toHaveBeenCalledTimes(1);
    expect(api.saveStreamCheckConfig).toHaveBeenCalledWith({
      timeoutSecs: 20,
      maxRetries: 3,
      degradedThresholdMs: 5000,
    });
    expect(screen.getByRole("status")).toHaveTextContent(
      "common.autoSave.saved",
    );
  });

  it("an out-of-range value is marked and blocks the save", async () => {
    await renderLoaded();
    const timeout = field("streamCheck.timeout");
    fireEvent.change(timeout, { target: { value: "1" } });
    expect(timeout).toHaveAttribute("aria-invalid", "true");
    expect(timeout).toHaveAccessibleDescription("common.autoSave.intRange");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(api.saveStreamCheckConfig).not.toHaveBeenCalled();
  });

  it("flushes a pending edit when the section unmounts", async () => {
    const { unmount } = await renderLoaded();
    fireEvent.change(field("streamCheck.degradedThreshold"), {
      target: { value: "7000" },
    });
    unmount();
    expect(api.saveStreamCheckConfig).toHaveBeenCalledWith(
      expect.objectContaining({ degradedThresholdMs: 7000 }),
    );
  });

  it("shows a failed save in the status line", async () => {
    api.saveStreamCheckConfig.mockRejectedValue(new Error("locked"));
    await renderLoaded();
    fireEvent.change(field("streamCheck.maxRetries"), {
      target: { value: "4" },
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(screen.getByRole("status")).toHaveTextContent(
      "common.autoSave.failed",
    );
  });

  it("shows a load error but keeps the form usable", async () => {
    api.getStreamCheckConfig.mockRejectedValue("no db");
    await renderLoaded();
    expect(screen.getByText("no db")).toBeInTheDocument();
    expect(field("streamCheck.timeout")).toHaveValue(8);
  });
});
