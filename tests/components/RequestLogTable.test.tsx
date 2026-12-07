import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  parseStatusFilter,
  RequestLogTable,
} from "@/components/usage/RequestLogTable";
import type { RequestLog, UsageRangeSelection } from "@/types/usage";

const useRequestLogsMock = vi.hoisted(() => vi.fn());
const saveMock = vi.hoisted(() => vi.fn());
const exportRequestLogsCsvMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  warning: vi.fn(),
  error: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (
      key: string,
      options?: {
        defaultValue?: string;
        rows?: string;
        message?: string;
      },
    ) => {
      if (options?.defaultValue) return options.defaultValue;
      if (options?.rows !== undefined) return `${key} rows=${options.rows}`;
      if (options?.message !== undefined) {
        return `${key} message=${options.message}`;
      }
      return key;
    },
    i18n: {
      resolvedLanguage: "en",
      language: "en",
    },
  }),
}));

vi.mock("@/lib/query/usage", () => ({
  useRequestLogs: (args: unknown) => useRequestLogsMock(args),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  save: (options: unknown) => saveMock(options),
}));

vi.mock("@/lib/api/usage", () => ({
  usageApi: {
    exportRequestLogsCsv: (filters: unknown, filePath: string) =>
      exportRequestLogsCsvMock(filters, filePath),
  },
}));

vi.mock("sonner", () => ({ toast: toastMock }));

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, ...props }: any) => (
    <button {...props}>{children}</button>
  ),
}));

vi.mock("@/components/ui/input", () => ({
  Input: (props: any) => <input {...props} />,
}));

// A native <select> so tests can pick an option and see onValueChange fire.
vi.mock("@/components/ui/select", () => ({
  Select: ({ value, onValueChange, children }: any) => (
    <select
      data-testid="status-filter"
      value={value}
      onChange={(event) => onValueChange?.(event.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: () => null,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ value, children }: any) => (
    <option value={value}>{children}</option>
  ),
  SelectSeparator: () => null,
}));

vi.mock("@/components/ui/table", () => ({
  Table: ({ children }: any) => <table>{children}</table>,
  TableBody: ({ children }: any) => <tbody>{children}</tbody>,
  TableCell: ({ children, ...props }: any) => <td {...props}>{children}</td>,
  TableHead: ({ children, ...props }: any) => <th {...props}>{children}</th>,
  TableHeader: ({ children }: any) => <thead>{children}</thead>,
  TableRow: ({ children }: any) => <tr>{children}</tr>,
}));

const makeLog = (overrides: Partial<RequestLog> = {}): RequestLog => ({
  requestId: "req-1",
  providerId: "provider-1",
  providerName: "Provider One",
  appType: "claude",
  model: "claude-sonnet",
  costMultiplier: "1",
  inputTokens: 1234,
  outputTokens: 56,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  inputCostUsd: "0.001",
  outputCostUsd: "0.002",
  cacheReadCostUsd: "0",
  cacheCreationCostUsd: "0",
  totalCostUsd: "0.003",
  isStreaming: true,
  latencyMs: 1500,
  statusCode: 200,
  createdAt: 1_710_000_000,
  ...overrides,
});

describe("parseStatusFilter", () => {
  it("maps class values to statusClass only", () => {
    expect(parseStatusFilter("class:success")).toEqual({
      statusClass: "success",
    });
    expect(parseStatusFilter("class:error")).toEqual({ statusClass: "error" });
    expect(parseStatusFilter("class:4xx")).toEqual({ statusClass: "4xx" });
    expect(parseStatusFilter("class:5xx")).toEqual({ statusClass: "5xx" });
  });

  it("maps code values to statusCode only", () => {
    expect(parseStatusFilter("code:200")).toEqual({ statusCode: 200 });
    expect(parseStatusFilter("code:529")).toEqual({ statusCode: 529 });
  });

  it("treats all and unknown values as no status filter", () => {
    expect(parseStatusFilter("all")).toEqual({});
    expect(parseStatusFilter("class:bogus")).toEqual({});
    expect(parseStatusFilter("code:abc")).toEqual({});
    expect(parseStatusFilter("code:99")).toEqual({});
    // Unprefixed values cannot collide with a class or a code.
    expect(parseStatusFilter("500")).toEqual({});
    expect(parseStatusFilter("error")).toEqual({});
  });
});

describe("RequestLogTable", () => {
  beforeEach(() => {
    useRequestLogsMock.mockReset();
    useRequestLogsMock.mockImplementation(
      ({ page = 0, pageSize = 20 }: { page?: number; pageSize?: number }) => ({
        data: {
          data: [],
          total: 120,
          page,
          pageSize,
        },
        isLoading: false,
      }),
    );
  });

  it("resets pagination when the dashboard range changes", async () => {
    const initialRange: UsageRangeSelection = { preset: "today" };
    const nextRange: UsageRangeSelection = {
      preset: "custom",
      customStartDate: 1_710_000_000,
      customEndDate: 1_710_086_400,
    };

    const { rerender } = render(
      <RequestLogTable
        range={initialRange}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "2" }));

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 1,
          range: initialRange,
        }),
      );
    });

    rerender(
      <RequestLogTable
        range={nextRange}
        rangeLabel="Custom"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 0,
          range: nextRange,
        }),
      );
    });
  });

  it("renders error state when logs query fails", () => {
    const refetch = vi.fn(() => Promise.resolve());
    useRequestLogsMock.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error("database is locked"),
      refetch,
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("usage.queryFailed");
    expect(alert).toHaveTextContent("database is locked");
    expect(screen.queryByText("usage.noData")).not.toBeInTheDocument();

    fireEvent.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("keeps loaded logs and shows a stale note when a refetch fails", () => {
    useRequestLogsMock.mockReturnValue({
      data: { data: [], total: 0, page: 0, pageSize: 20 },
      isLoading: false,
      isError: true,
      error: "timeout",
      refetch: vi.fn(),
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("usage.staleData");
    expect(screen.getByText("usage.noData")).toBeInTheDocument();
  });

  it("gives status codes dark-mode variants", () => {
    useRequestLogsMock.mockReturnValue({
      data: {
        data: [
          makeLog({ requestId: "ok", statusCode: 200 }),
          makeLog({ requestId: "bad", statusCode: 502 }),
        ],
        total: 2,
        page: 0,
        pageSize: 20,
      },
      isLoading: false,
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    // Scope to the table: the status filter also lists 502 as an option.
    const table = within(screen.getByTestId("request-log-table"));
    expect(table.getByText("200")).toHaveClass(
      "text-green-600",
      "dark:text-green-400",
    );
    expect(table.getByText("502")).toHaveClass(
      "text-red-600",
      "dark:text-red-400",
    );
  });

  it("opens the detail dialog for a row", async () => {
    useRequestLogsMock.mockReturnValue({
      data: {
        data: [
          makeLog({ requestId: "ok", model: "model-ok" }),
          makeLog({
            requestId: "failed",
            model: "model-failed",
            statusCode: 502,
            errorMessage: "upstream overloaded: try again later",
          }),
        ],
        total: 2,
        page: 0,
        pageSize: 20,
      },
      isLoading: false,
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const buttons = screen.getAllByRole("button", {
      name: "usage.viewDetails",
    });
    expect(buttons).toHaveLength(2);
    // The failing row previews the upstream error on hover.
    expect(buttons[1]).toHaveAttribute(
      "title",
      "upstream overloaded: try again later",
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    fireEvent.click(buttons[1]);

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("upstream overloaded: try again later"),
    ).toBeInTheDocument();
    expect(within(dialog).getAllByText("model-failed").length).toBeGreaterThan(
      0,
    );

    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.close" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    // Re-open another row, then dismiss with Escape.
    fireEvent.click(buttons[0]);
    const second = await screen.findByRole("dialog");
    expect(within(second).getAllByText("model-ok").length).toBeGreaterThan(0);
    fireEvent.keyDown(second, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  it("truncates long error previews in the details button title", () => {
    const longMessage = "x".repeat(300);
    useRequestLogsMock.mockReturnValue({
      data: {
        data: [makeLog({ statusCode: 500, errorMessage: longMessage })],
        total: 1,
        page: 0,
        pageSize: 20,
      },
      isLoading: false,
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const title =
      screen
        .getByRole("button", { name: "usage.viewDetails" })
        .getAttribute("title") ?? "";
    expect(title).toBe(`${"x".repeat(120)}…`);
  });

  it("pagination buttons have accessible names", () => {
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const previous = screen.getByRole("button", { name: "usage.previousPage" });
    const next = screen.getByRole("button", { name: "usage.nextPage" });
    expect(previous).toBeDisabled();
    expect(next).not.toBeDisabled();

    fireEvent.click(next);
    expect(useRequestLogsMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ page: 1 }),
    );
    expect(
      screen.getByRole("button", { name: "usage.previousPage" }),
    ).not.toBeDisabled();
  });

  it("resets pagination when the dashboard app filter changes", async () => {
    const range: UsageRangeSelection = { preset: "today" };
    const { rerender } = render(
      <RequestLogTable
        range={range}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "2" }));

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 1,
          range,
        }),
      );
    });

    rerender(
      <RequestLogTable
        range={range}
        rangeLabel="Today"
        appType="claude"
        refreshIntervalMs={0}
      />,
    );

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 0,
          range,
        }),
      );
    });
  });
  it("errors filter sends statusClass", async () => {
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const select = screen.getByTestId("status-filter");
    expect(
      within(select).getByRole("option", { name: "usage.statusFilter.errors" }),
    ).toHaveValue("class:error");

    // Move to page 2 first so the reset to page 1 is observable.
    fireEvent.click(screen.getByRole("button", { name: "2" }));
    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({ page: 1 }),
      );
    });

    fireEvent.change(select, { target: { value: "class:error" } });

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({ page: 0 }),
      );
    });
    const { filters } = useRequestLogsMock.mock.lastCall![0];
    expect(filters.statusClass).toBe("error");
    expect(filters).not.toHaveProperty("statusCode");

    // Switching to an exact code drops the class.
    fireEvent.change(select, { target: { value: "code:503" } });
    await waitFor(() => {
      expect(useRequestLogsMock.mock.lastCall![0].filters.statusCode).toBe(503);
    });
    expect(useRequestLogsMock.mock.lastCall![0].filters).not.toHaveProperty(
      "statusClass",
    );
  });

  it("offers the proxy failure codes as exact options", () => {
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const values = within(screen.getByTestId("status-filter"))
      .getAllByRole("option")
      .map((option) => option.getAttribute("value"));
    expect(values).toEqual([
      "all",
      "class:success",
      "class:error",
      "class:4xx",
      "class:5xx",
      "code:200",
      "code:400",
      "code:401",
      "code:403",
      "code:404",
      "code:429",
      "code:500",
      "code:502",
      "code:503",
      "code:504",
      "code:529",
    ]);
  });

  it("renders previous rows dimmed while placeholder data", () => {
    useRequestLogsMock.mockReturnValue({
      data: {
        data: [makeLog({ requestId: "prev", model: "model-from-page-1" })],
        total: 40,
        page: 0,
        pageSize: 20,
      },
      isLoading: false,
      isPlaceholderData: true,
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    expect(screen.getByText("model-from-page-1")).toBeInTheDocument();
    const table = screen.getByTestId("request-log-table");
    expect(table).toHaveAttribute("aria-busy", "true");
    expect(table).toHaveClass("opacity-60");
    expect(
      screen.queryByTestId("request-log-skeleton"),
    ).not.toBeInTheDocument();
  });

  it("shows the skeleton only when there is no data yet", () => {
    useRequestLogsMock.mockReturnValue({
      data: undefined,
      isLoading: true,
      isPlaceholderData: false,
    });

    const { rerender } = render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByTestId("request-log-skeleton")).toBeInTheDocument();

    useRequestLogsMock.mockReturnValue({
      data: { data: [makeLog()], total: 1, page: 0, pageSize: 20 },
      isLoading: false,
      isPlaceholderData: false,
    });
    rerender(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );
    expect(
      screen.queryByTestId("request-log-skeleton"),
    ).not.toBeInTheDocument();
    expect(screen.getByTestId("request-log-table")).not.toHaveAttribute(
      "aria-busy",
    );
  });
});

describe("RequestLogTable CSV export", () => {
  // Custom range with fixed bounds and no live end, so resolveUsageRange is
  // deterministic.
  const range: UsageRangeSelection = {
    preset: "custom",
    customStartDate: 1_710_000_000,
    customEndDate: 1_710_086_400,
  };

  const renderTable = () =>
    render(
      <RequestLogTable
        range={range}
        rangeLabel="Custom"
        appType="all"
        providerName="Relay One"
        model="gpt-5.5"
        refreshIntervalMs={0}
      />,
    );

  const exportButton = () =>
    screen.getByRole("button", { name: "usage.export.button" });

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 7, 9, 30));
    useRequestLogsMock.mockReset();
    useRequestLogsMock.mockReturnValue({
      data: { data: [], total: 0, page: 0, pageSize: 20 },
      isLoading: false,
    });
    saveMock.mockReset();
    exportRequestLogsCsvMock.mockReset();
    toastMock.success.mockReset();
    toastMock.warning.mockReset();
    toastMock.error.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("export saves the CSV with the current filters and range", async () => {
    saveMock.mockResolvedValue("/home/me/requests.csv");
    exportRequestLogsCsvMock.mockResolvedValue({
      rows: 1234,
      truncated: false,
    });
    renderTable();

    fireEvent.change(screen.getByTestId("status-filter"), {
      target: { value: "class:error" },
    });
    expect(exportButton()).toHaveAttribute("title", "usage.export.hint");
    fireEvent.click(exportButton());

    await waitFor(() => {
      expect(toastMock.success).toHaveBeenCalledWith(
        "usage.export.success rows=1,234",
      );
    });
    expect(saveMock).toHaveBeenCalledWith({
      defaultPath: "cc-switch-requests-20261207.csv",
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
    expect(exportRequestLogsCsvMock).toHaveBeenCalledTimes(1);
    const [filters, path] = exportRequestLogsCsvMock.mock.calls[0];
    expect(path).toBe("/home/me/requests.csv");
    expect(filters).toEqual({
      appType: undefined,
      providerName: "Relay One",
      model: "gpt-5.5",
      statusClass: "error",
      startDate: 1_710_000_000,
      endDate: 1_710_086_400,
    });
    expect(toastMock.error).not.toHaveBeenCalled();
    expect(exportButton()).not.toBeDisabled();
  });

  it("cancelling the save dialog does not export", async () => {
    saveMock.mockResolvedValue(null);
    renderTable();

    fireEvent.click(exportButton());

    await waitFor(() => expect(exportButton()).not.toBeDisabled());
    expect(saveMock).toHaveBeenCalledTimes(1);
    expect(exportRequestLogsCsvMock).not.toHaveBeenCalled();
    expect(toastMock.success).not.toHaveBeenCalled();
    expect(toastMock.warning).not.toHaveBeenCalled();
    expect(toastMock.error).not.toHaveBeenCalled();
  });

  it("a non-csv file name is rejected without exporting", async () => {
    saveMock.mockResolvedValue("/home/me/requests");
    renderTable();

    fireEvent.click(exportButton());

    await waitFor(() => {
      expect(toastMock.error).toHaveBeenCalledWith(
        "usage.export.invalidExtension",
      );
    });
    expect(exportRequestLogsCsvMock).not.toHaveBeenCalled();
  });

  it("a truncated export shows the truncation toast", async () => {
    saveMock.mockResolvedValue("C:\\Users\\me\\requests.CSV");
    exportRequestLogsCsvMock.mockResolvedValue({
      rows: 100_000,
      truncated: true,
    });
    renderTable();

    fireEvent.click(exportButton());

    await waitFor(() => {
      expect(toastMock.warning).toHaveBeenCalledWith(
        "usage.export.truncated rows=100,000",
      );
    });
    expect(toastMock.success).not.toHaveBeenCalled();
  });

  it("a failed export shows the error toast", async () => {
    saveMock.mockResolvedValue("/home/me/requests.csv");
    exportRequestLogsCsvMock.mockRejectedValue(new Error("disk full"));
    renderTable();

    fireEvent.click(exportButton());

    await waitFor(() => {
      expect(toastMock.error).toHaveBeenCalledWith(
        "usage.export.failed message=disk full",
      );
    });
    expect(exportButton()).not.toBeDisabled();
  });

  it("the export button is disabled while the dialog is open", async () => {
    let closeDialog!: (path: string | null) => void;
    saveMock.mockReturnValue(
      new Promise<string | null>((resolve) => {
        closeDialog = resolve;
      }),
    );
    renderTable();

    fireEvent.click(exportButton());
    await waitFor(() => expect(exportButton()).toBeDisabled());
    fireEvent.click(exportButton());
    expect(saveMock).toHaveBeenCalledTimes(1);

    await act(async () => {
      closeDialog(null);
    });
    await waitFor(() => expect(exportButton()).not.toBeDisabled());
    expect(saveMock).toHaveBeenCalledTimes(1);
    expect(exportRequestLogsCsvMock).not.toHaveBeenCalled();
  });
});
