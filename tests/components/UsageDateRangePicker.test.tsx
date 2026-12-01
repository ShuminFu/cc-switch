import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { UsageRangeSelection } from "@/types/usage";
import { UsageDateRangePicker } from "@/components/usage/UsageDateRangePicker";

// The test i18n language is "zh", which the picker maps to zh-CN.
const LOCALE = "zh-CN";
const ts = (y: number, m: number, d: number, h = 0, min = 0) =>
  Math.floor(new Date(y, m - 1, d, h, min).getTime() / 1000);
// A11Y-04: days are cells of a WAI-ARIA date grid.
const dayButton = (y: number, m: number, d: number) =>
  screen.getByRole("gridcell", {
    name: new Date(y, m - 1, d).toLocaleDateString(LOCALE),
  });
const monthTitle = (y: number, m: number) =>
  new Date(y, m - 1, 1).toLocaleDateString(LOCALE, {
    year: "numeric",
    month: "long",
  });

const custom: UsageRangeSelection = {
  preset: "custom",
  customStartDate: ts(2025, 3, 5, 10, 0),
  customEndDate: ts(2025, 3, 12, 18, 30),
};

function open(selection: UsageRangeSelection = custom) {
  const onApply = vi.fn();
  render(
    <UsageDateRangePicker
      selection={selection}
      onApply={onApply}
      triggerLabel="range-trigger"
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "range-trigger" }));
  return onApply;
}

const confirm = () =>
  fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));

describe("UsageDateRangePicker (QA-09)", () => {
  it("applies a preset and closes", () => {
    const onApply = open();
    fireEvent.click(screen.getByRole("button", { name: "usage.preset7d" }));
    expect(onApply).toHaveBeenCalledWith({ preset: "7d" });
    expect(
      screen.queryByRole("button", { name: "common.confirm" }),
    ).not.toBeInTheDocument();
  });

  it("opens on the selected range and re-applies it unchanged", () => {
    const onApply = open();
    expect(screen.getByDisplayValue("2025-03-05")).toBeInTheDocument();
    expect(screen.getByDisplayValue("2025-03-12")).toBeInTheDocument();
    expect(screen.getByDisplayValue("18:30")).toBeInTheDocument();
    expect(screen.getByText(monthTitle(2025, 3))).toBeInTheDocument();
    expect(dayButton(2025, 3, 5)).toHaveAttribute("aria-selected", "true");
    expect(dayButton(2025, 3, 8)).toHaveAttribute("aria-selected", "false");

    confirm();
    expect(onApply).toHaveBeenCalledWith({
      preset: "custom",
      customStartDate: custom.customStartDate,
      customEndDate: custom.customEndDate,
      liveEndTime: false,
    });
  });

  it("picks start then end on the calendar, keeping the times of day", () => {
    const onApply = open();
    fireEvent.click(dayButton(2025, 3, 2)); // start
    fireEvent.click(dayButton(2025, 3, 20)); // end
    confirm();
    expect(onApply).toHaveBeenCalledWith(
      expect.objectContaining({
        customStartDate: ts(2025, 3, 2, 10, 0),
        customEndDate: ts(2025, 3, 20, 18, 30),
      }),
    );
  });

  it("moves the end forward when the new start is after it", () => {
    const onApply = open();
    fireEvent.click(dayButton(2025, 3, 25));
    confirm();
    expect(onApply).toHaveBeenCalledWith(
      expect.objectContaining({
        customStartDate: ts(2025, 3, 25, 10, 0),
        customEndDate: ts(2025, 3, 25, 10, 0),
      }),
    );
  });

  it("treats an end before the start as a new start", () => {
    const onApply = open();
    fireEvent.click(dayButton(2025, 3, 8)); // start, then end field active
    fireEvent.click(dayButton(2025, 3, 3)); // before start -> new start
    fireEvent.click(dayButton(2025, 3, 10)); // end
    expect(screen.getByDisplayValue("2025-03-03")).toBeInTheDocument();
    expect(screen.getByDisplayValue("2025-03-10")).toBeInTheDocument();
    confirm();
    expect(onApply).toHaveBeenCalledWith(
      expect.objectContaining({ customEndDate: ts(2025, 3, 10, 18, 30) }),
    );
  });

  it("follows a day picked from the neighbouring month", () => {
    open();
    // The March 2025 grid starts on Sunday 23 Feb.
    fireEvent.click(dayButton(2025, 2, 23));
    expect(screen.getByText(monthTitle(2025, 2))).toBeInTheDocument();
  });

  it("navigates months and jumps back to today", () => {
    open();
    fireEvent.click(screen.getByRole("button", { name: "a11y.next" }));
    expect(screen.getByText(monthTitle(2025, 4))).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "a11y.previous" }));
    fireEvent.click(screen.getByRole("button", { name: "a11y.previous" }));
    expect(screen.getByText(monthTitle(2025, 2))).toBeInTheDocument();

    fireEvent.click(screen.getByText(monthTitle(2025, 2)));
    const now = new Date();
    expect(
      screen.getByText(monthTitle(now.getFullYear(), now.getMonth() + 1)),
    ).toBeInTheDocument();
    expect(
      dayButton(now.getFullYear(), now.getMonth() + 1, now.getDate()),
    ).toHaveAttribute("aria-current", "date");
  });

  it("edits dates and times by typing, ignoring incomplete input", () => {
    const onApply = open();
    fireEvent.change(screen.getByDisplayValue("2025-03-05"), {
      target: { value: "2025-01-15" },
    });
    expect(screen.getByText(monthTitle(2025, 1))).toBeInTheDocument();
    fireEvent.change(screen.getByDisplayValue("10:00"), {
      target: { value: "07:45" },
    });
    // Cleared inputs leave the value unchanged.
    fireEvent.change(screen.getByDisplayValue("18:30"), {
      target: { value: "" },
    });
    fireEvent.change(screen.getByDisplayValue("2025-03-12"), {
      target: { value: "" },
    });
    confirm();
    expect(onApply).toHaveBeenCalledWith(
      expect.objectContaining({
        customStartDate: ts(2025, 1, 15, 7, 45),
        customEndDate: custom.customEndDate,
      }),
    );
  });

  it("refuses a start after the end", () => {
    const onApply = open();
    fireEvent.change(screen.getByDisplayValue("2025-03-05"), {
      target: { value: "2025-04-01" },
    });
    confirm();
    expect(screen.getByText("usage.invalidTimeRangeOrder")).toBeInTheDocument();
    expect(onApply).not.toHaveBeenCalled();
  });

  it("uses a live end time that follows now and freezes the end field", () => {
    const onApply = open();
    const before = Math.floor(Date.now() / 1000);
    fireEvent.click(screen.getByRole("checkbox"));
    expect(screen.getByRole("checkbox")).toBeChecked();

    // In live mode the calendar only moves the start date.
    fireEvent.click(dayButton(2025, 3, 1));
    // The end field ignores edits.
    const today = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const endDate = screen.getByDisplayValue(
      `${today.getFullYear()}-${pad(today.getMonth() + 1)}-${pad(today.getDate())}`,
    );
    expect(endDate).toHaveAttribute("readonly");
    fireEvent.change(endDate, { target: { value: "2025-03-09" } });

    confirm();
    const applied = onApply.mock.calls[0][0] as UsageRangeSelection;
    expect(applied.liveEndTime).toBe(true);
    expect(applied.customStartDate).toBe(ts(2025, 3, 1, 10, 0));
    expect(applied.customEndDate).toBeGreaterThanOrEqual(before);
  });

  it("reopens a live range with live mode on, and cancel keeps the selection", () => {
    const onApply = open({ ...custom, liveEndTime: true });
    expect(screen.getByRole("checkbox")).toBeChecked();
    fireEvent.click(screen.getByRole("checkbox"));
    expect(screen.getByRole("checkbox")).not.toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(onApply).not.toHaveBeenCalled();
  });

  it("opens a preset selection on the preset's range", () => {
    open({ preset: "today" });
    const now = new Date();
    expect(
      screen.getByText(monthTitle(now.getFullYear(), now.getMonth() + 1)),
    ).toBeInTheDocument();
    expect(screen.getByRole("checkbox")).not.toBeChecked();
  });
});
