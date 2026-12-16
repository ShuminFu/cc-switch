import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { UsageDateRangePicker } from "@/components/usage/UsageDateRangePicker";
import type { UsageRangeSelection } from "@/types/usage";

// CCS-088 / F3-10: the date range picker's state transitions (presets,
// custom range validation, live end time) had no direct test.

const ts = (y: number, m: number, d: number, h = 0, min = 0) =>
  Math.floor(new Date(y, m - 1, d, h, min).getTime() / 1000);

const custom: UsageRangeSelection = {
  preset: "custom",
  customStartDate: ts(2026, 3, 1, 8, 30),
  customEndDate: ts(2026, 3, 10, 18, 0),
};

function open(selection: UsageRangeSelection = custom) {
  const onApply = vi.fn();
  render(
    <UsageDateRangePicker
      selection={selection}
      onApply={onApply}
      triggerLabel="Range"
    />,
  );
  fireEvent.click(screen.getByTitle("Range"));
  const dates = () =>
    Array.from(
      document.querySelectorAll<HTMLInputElement>('input[type="date"]'),
    );
  const times = () =>
    Array.from(
      document.querySelectorAll<HTMLInputElement>('input[type="time"]'),
    );
  return { onApply, dates, times };
}

describe("UsageDateRangePicker", () => {
  it("applies a preset and closes", () => {
    const { onApply } = open();
    fireEvent.click(screen.getByRole("button", { name: "7d" }));
    expect(onApply).toHaveBeenCalledWith({ preset: "7d" });
    expect(screen.queryByRole("button", { name: "Confirm" })).toBeNull();
  });

  it("opens with the current custom range in the fields", () => {
    const { dates, times } = open();
    expect(dates().map((input) => input.value)).toEqual([
      "2026-03-01",
      "2026-03-10",
    ]);
    expect(times().map((input) => input.value)).toEqual(["08:30", "18:00"]);
  });

  it("rejects a start after the end", () => {
    const { onApply, dates } = open();
    fireEvent.change(dates()[0], { target: { value: "2026-03-20" } });
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    expect(
      screen.getByText("Start time cannot be later than end time"),
    ).toBeInTheDocument();
    expect(onApply).not.toHaveBeenCalled();
  });

  it("rejects a range longer than the maximum", () => {
    const { onApply, dates } = open();
    fireEvent.change(dates()[0], { target: { value: "2024-01-01" } });
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    expect(
      screen.getByText("The range can be at most 366 days."),
    ).toBeInTheDocument();
    expect(onApply).not.toHaveBeenCalled();
  });

  it("applies an edited custom range with its times", () => {
    const { onApply, dates, times } = open();
    fireEvent.change(dates()[1], { target: { value: "2026-03-12" } });
    fireEvent.change(times()[1], { target: { value: "09:15" } });
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    expect(onApply).toHaveBeenCalledWith({
      preset: "custom",
      customStartDate: ts(2026, 3, 1, 8, 30),
      customEndDate: ts(2026, 3, 12, 9, 15),
      liveEndTime: false,
    });
  });

  it("picking an end day before the start makes it the new start", () => {
    const { onApply, dates } = open();
    // Start field is active first; picking a day moves focus to the end.
    fireEvent.click(
      screen.getByRole("button", {
        name: new Date(2026, 2, 5).toLocaleDateString("en-US"),
      }),
    );
    expect(dates()[0].value).toBe("2026-03-05");
    fireEvent.click(
      screen.getByRole("button", {
        name: new Date(2026, 2, 3).toLocaleDateString("en-US"),
      }),
    );
    expect(dates()[0].value).toBe("2026-03-03");
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    expect(onApply).toHaveBeenCalledTimes(1);
  });

  it("live end time follows now and is applied", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 2, 11, 12, 0));
    try {
      const { onApply } = open();
      fireEvent.click(screen.getByRole("checkbox"));
      fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
      expect(onApply).toHaveBeenCalledWith(
        expect.objectContaining({
          liveEndTime: true,
          customEndDate: ts(2026, 3, 11, 12, 0),
        }),
      );
    } finally {
      vi.useRealTimers();
    }
  });
});
