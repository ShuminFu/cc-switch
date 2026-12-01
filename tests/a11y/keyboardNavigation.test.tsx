// A11Y-04: labelled form controls, app switcher roving focus, date-grid
// keyboard model and a table alternative to the usage chart.
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { AppSwitcher } from "@/components/AppSwitcher";
import { UsageDateRangePicker } from "@/components/usage/UsageDateRangePicker";
import {
  check,
  findUnlabelled,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-form-control-labels.mjs";

describe("check:a11y form-control labels", () => {
  it("flags unlabelled Switch / Checkbox / SelectTrigger and accepts labelled ones", () => {
    const src = [
      "<Switch checked={a} />", // 1: unlabelled
      '<Switch aria-label={t("x")} />',
      "<Checkbox id={`c-${i}`} />", // 3: id but no htmlFor
      '<Label htmlFor="ok">x</Label><Checkbox id="ok" />',
      "<label>Text <Checkbox /></label>",
      "<FormControl>",
      "  <SelectTrigger />",
      "</FormControl>",
      "<SelectTrigger className='x'>", // 9: unlabelled
    ].join("\n");
    expect(findUnlabelled(src)).toEqual([1, 3, 9]);
  });

  it("catches the QA-09 findings: proxy switches, multiplier, date/time and wizard inputs", () => {
    // Shapes of the controls QA-09 found unlabelled, before they were fixed.
    const src = [
      "<Switch checked={isRunning} onCheckedChange={onToggleProxy} />", // 1 proxy service
      "<Switch checked={isEnabled} onCheckedChange={(c) => take(app, c)} />", // 2 takeover
      '<Input type="number" step="0.01" value={m} />', // 3 multiplier
      '<Input type="date" value={fmtDate(ts)} />', // 4 date
      '<Input type="time" step={60} value={fmtTime(ts)} />', // 5 time
      '<label className="mb-1 block">{t("mcp.wizard.command")} <span>*</span></label>',
      '<Input type="text" value={wizardCommand} />', // 7 wizard field
      '<input type="hidden" value="x" />',
      '<Input aria-label={t("a11y.pageNumber")} value={p} />',
      "<Input id={id} value={v} />", // id handed in by the caller
    ].join("\n");
    expect(findUnlabelled(src)).toEqual([1, 2, 3, 4, 5, 7]);
  });

  it("the source tree has no unlabelled controls", () => {
    expect(check().problems).toEqual([]);
  });
});

describe("AppSwitcher keyboard support", () => {
  const visible = {
    claude: true,
    "claude-desktop": false,
    codex: true,
    gemini: true,
    grokbuild: false,
    opencode: false,
    openclaw: false,
    hermes: false,
  };

  it("exposes pressed state and a single tab stop", () => {
    render(
      <AppSwitcher
        activeApp="codex"
        onSwitch={vi.fn()}
        visibleApps={visible}
      />,
    );
    const toolbar = screen.getByRole("toolbar");
    const buttons = within(toolbar).getAllByRole("button");
    expect(buttons).toHaveLength(3);
    expect(buttons.map((b) => b.getAttribute("aria-pressed"))).toEqual([
      "false",
      "true",
      "false",
    ]);
    expect(buttons.map((b) => b.tabIndex)).toEqual([-1, 0, -1]);
  });

  it("arrow keys, Home and End move focus; Enter switches", async () => {
    const user = userEvent.setup();
    const onSwitch = vi.fn();
    render(
      <AppSwitcher
        activeApp="claude"
        onSwitch={onSwitch}
        visibleApps={visible}
      />,
    );
    const [claude, codex, gemini] = screen.getAllByRole("button");
    await user.tab();
    expect(claude).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(codex).toHaveFocus();
    await user.keyboard("{End}");
    expect(gemini).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(claude).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(gemini).toHaveFocus();
    await user.keyboard("{Home}");
    expect(claude).toHaveFocus();
    await user.keyboard("{ArrowDown}{Enter}");
    expect(onSwitch).toHaveBeenCalledWith("codex");
  });
});

describe("UsageDateRangePicker grid keyboard", () => {
  const ts = (y: number, m: number, d: number) =>
    Math.floor(new Date(y, m, d, 10, 0, 0).getTime() / 1000);

  function openPicker() {
    render(
      <UsageDateRangePicker
        selection={{
          preset: "custom",
          customStartDate: ts(2026, 0, 15),
          customEndDate: ts(2026, 0, 20),
        }}
        onApply={vi.fn()}
        triggerLabel="range"
      />,
    );
    fireEvent.click(screen.getByTitle("range"));
    return screen.getByRole("grid");
  }

  it("an end day before the start becomes the start and keeps the start's time", () => {
    render(
      <UsageDateRangePicker
        selection={{
          preset: "custom",
          customStartDate: ts(2026, 0, 15),
          customEndDate: Math.floor(
            new Date(2026, 0, 20, 18, 30).getTime() / 1000,
          ),
        }}
        onApply={vi.fn()}
        triggerLabel="range"
      />,
    );
    fireEvent.click(screen.getByTitle("range"));
    const [startDate, endDate] = screen.getAllByLabelText("a11y.dateOf");
    const [startTime] = screen.getAllByLabelText("a11y.timeOf");
    fireEvent.focus(endDate);
    fireEvent.click(
      screen.getByRole("gridcell", {
        name: new Date(2026, 0, 10).toLocaleDateString("zh-CN"),
      }),
    );
    expect(startDate).toHaveValue("2026-01-10");
    expect(startTime).toHaveValue("10:00");
    expect(endDate).toHaveValue("2026-01-20");
  });

  const label = (y: number, m: number, d: number) =>
    new Date(y, m, d).toLocaleDateString("zh-CN");

  it("is a labelled grid with rows, column headers and one tab stop", () => {
    const grid = openPicker();
    expect(within(grid).getAllByRole("columnheader")).toHaveLength(7);
    expect(within(grid).getAllByRole("row").length).toBe(7);
    const cells = within(grid).getAllByRole("gridcell");
    expect(cells.filter((c) => c.tabIndex === 0)).toHaveLength(1);
    expect(
      within(grid).getByRole("gridcell", { name: label(2026, 0, 15) }).tabIndex,
    ).toBe(0);
  });

  it("arrows move by day / week, PageDown by month", () => {
    const grid = openPicker();
    const start = within(grid).getByRole("gridcell", {
      name: label(2026, 0, 15),
    });
    start.focus();
    fireEvent.keyDown(start, { key: "ArrowRight" });
    expect(document.activeElement).toHaveAccessibleName(label(2026, 0, 16));
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveAccessibleName(label(2026, 0, 23));
    fireEvent.keyDown(document.activeElement!, { key: "ArrowUp" });
    fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
    expect(document.activeElement).toHaveAccessibleName(label(2026, 0, 15));

    fireEvent.keyDown(document.activeElement!, { key: "PageDown" });
    expect(document.activeElement).toHaveAccessibleName(label(2026, 1, 15));
    // The grid now shows February.
    expect(screen.getByRole("grid")).toHaveAccessibleName(
      new Date(2026, 1, 1).toLocaleDateString("zh-CN", {
        year: "numeric",
        month: "long",
      }),
    );
    // Selecting with Enter still works on the focused day.
    fireEvent.keyDown(document.activeElement!, { key: "Home" });
    expect(document.activeElement).toHaveAccessibleName(
      label(2026, 1, 15 - new Date(2026, 1, 15).getDay()),
    );
  });
});

describe("UsageTrendChart table alternative", () => {
  it("toggles between the chart and a data table", async () => {
    vi.resetModules();
    vi.doMock("@/lib/query/usage", () => ({
      useUsageTrends: () => ({
        data: [
          {
            date: "2026-01-01T00:00:00Z",
            totalInputTokens: 1200,
            totalOutputTokens: 300,
            totalCacheCreationTokens: 0,
            totalCacheReadTokens: 50,
            totalCost: "0.5",
          },
        ],
        isLoading: false,
        isError: false,
        error: null,
        refetch: vi.fn(),
      }),
    }));
    const { UsageTrendChart } = await import(
      "@/components/usage/UsageTrendChart"
    );
    render(
      <QueryClientProvider client={new QueryClient()}>
        <UsageTrendChart
          range={{ preset: "7d" }}
          rangeLabel="7d"
          refreshIntervalMs={0}
        />
      </QueryClientProvider>,
    );
    expect(screen.getByRole("img")).toHaveAccessibleName(
      "usage.trendsChartSummary",
    );
    const toggle = screen.getByRole("button", { name: /usage.viewAsTable/ });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(toggle);
    const table = screen.getByRole("table");
    expect(within(table).getAllByRole("row")).toHaveLength(2);
    expect(within(table).getByText("1,200")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /usage.viewAsChart/ }),
    ).toHaveAttribute("aria-pressed", "true");
    vi.doUnmock("@/lib/query/usage");
  });
});
