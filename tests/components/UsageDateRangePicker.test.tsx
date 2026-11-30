import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { UsageDateRangePicker } from "@/components/usage/UsageDateRangePicker";
import type { UsageRangeSelection } from "@/types/usage";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: { defaultValue?: string }) =>
      opts?.defaultValue ?? key,
    i18n: { language: "en", resolvedLanguage: "en" },
  }),
}));

const ts = (y: number, m: number, d: number, h = 0, min = 0) =>
  Math.floor(new Date(y, m - 1, d, h, min).getTime() / 1000);

const customSelection: UsageRangeSelection = {
  preset: "custom",
  customStartDate: ts(2026, 3, 10, 8, 30),
  customEndDate: ts(2026, 3, 12, 18, 0),
};

function open(selection: UsageRangeSelection = customSelection) {
  const onApply = vi.fn();
  render(
    <UsageDateRangePicker
      selection={selection}
      onApply={onApply}
      triggerLabel="Mar 10 – Mar 12"
    />,
  );
  fireEvent.click(screen.getByTitle("Mar 10 – Mar 12"));
  return onApply;
}

describe("UsageDateRangePicker", () => {
  it("applies a preset shortcut", () => {
    const onApply = open({ preset: "7d" });
    fireEvent.click(screen.getByRole("button", { name: "7d" }));
    expect(onApply).toHaveBeenCalledWith({ preset: "7d" });
  });

  it("seeds the fields from a custom selection and applies edits", () => {
    const onApply = open();
    const dates = screen.getAllByDisplayValue(/2026-03-1[02]/);
    expect(dates.map((i) => (i as HTMLInputElement).value)).toEqual([
      "2026-03-10",
      "2026-03-12",
    ]);
    expect(screen.getByDisplayValue("08:30")).toBeInTheDocument();

    fireEvent.change(dates[0], { target: { value: "2026-03-11" } });
    fireEvent.change(screen.getByDisplayValue("08:30"), {
      target: { value: "09:15" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));

    expect(onApply).toHaveBeenCalledWith({
      preset: "custom",
      customStartDate: ts(2026, 3, 11, 9, 15),
      customEndDate: customSelection.customEndDate,
      liveEndTime: false,
    });
  });

  it("rejects a start after the end", () => {
    const onApply = open();
    const [start] = screen.getAllByDisplayValue(/2026-03-1[02]/);
    fireEvent.change(start, { target: { value: "2026-03-20" } });
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    expect(onApply).not.toHaveBeenCalled();
    expect(screen.getByText("usage.invalidTimeRangeOrder")).toBeInTheDocument();
  });

  it("ignores malformed date and time input", () => {
    const onApply = open();
    const [start] = screen.getAllByDisplayValue(/2026-03-1[02]/);
    fireEvent.change(start, { target: { value: "" } });
    fireEvent.change(screen.getByDisplayValue("18:00"), {
      target: { value: "" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    expect(onApply).toHaveBeenCalledWith(
      expect.objectContaining({
        customStartDate: customSelection.customStartDate,
        customEndDate: customSelection.customEndDate,
      }),
    );
  });

  it("picks days on the calendar for start and end", () => {
    const onApply = open();
    const day = (d: number) =>
      screen.getByRole("button", {
        name: new Date(2026, 2, d).toLocaleDateString("en-US"),
      });
    // Start field is active first, then the end field.
    fireEvent.click(day(3));
    fireEvent.click(day(5));
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    const applied = onApply.mock.calls[0][0];
    expect(new Date(applied.customStartDate * 1000).getDate()).toBe(3);
    expect(new Date(applied.customEndDate * 1000).getDate()).toBe(5);
  });

  it("navigates months and returns to today", () => {
    open();
    const title = () =>
      screen.getByTitle("usage.presetToday").textContent ?? "";
    expect(title()).toContain("March");
    fireEvent.click(screen.getByRole("button", { name: "common.next" }));
    expect(title()).toContain("April");
    fireEvent.click(screen.getByRole("button", { name: "common.previous" }));
    fireEvent.click(screen.getByRole("button", { name: "common.previous" }));
    expect(title()).toContain("February");
    fireEvent.click(screen.getByTitle("usage.presetToday"));
    expect(title()).toContain(
      new Date().toLocaleDateString("en-US", { month: "long" }),
    );
  });

  it("live end time makes the end field read-only", () => {
    const onApply = open();
    fireEvent.click(screen.getByRole("checkbox"));
    const [, end] = screen.getAllByDisplayValue(/\d{4}-\d{2}-\d{2}/);
    expect(end).toHaveAttribute("readonly");
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    expect(onApply).toHaveBeenCalledWith(
      expect.objectContaining({ liveEndTime: true }),
    );
  });

  it("cancel closes without applying", () => {
    const onApply = open();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(onApply).not.toHaveBeenCalled();
    expect(screen.queryByText("usage.customRangeHint")).not.toBeInTheDocument();
  });
});
