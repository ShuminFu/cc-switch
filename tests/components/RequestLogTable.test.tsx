import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import type { RequestLog, UsageRangeSelection } from "@/types/usage";

const useRequestLogsMock = vi.hoisted(() => vi.fn());
const useRequestDetailMock = vi.hoisted(() => vi.fn());
const getRequestLogsMock = vi.hoisted(() => vi.fn());
const saveTextExportMock = vi.hoisted(() => vi.fn());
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
      },
    ) => options?.defaultValue ?? key,
    i18n: {
      resolvedLanguage: "en",
      language: "en",
    },
  }),
}));

vi.mock("@/lib/query/usage", () => ({
  useRequestLogs: (args: unknown) => useRequestLogsMock(args),
  useRequestDetail: (id: string) => useRequestDetailMock(id),
}));

vi.mock("@/lib/api/usage", () => ({
  usageApi: {
    getRequestLogs: (...args: unknown[]) => getRequestLogsMock(...args),
    saveTextExport: (...args: unknown[]) => saveTextExportMock(...args),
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

// Items render as clickable options that report their value to the Select's onValueChange.
vi.mock("@/components/ui/select", async () => {
  const { createContext, useContext } = await import("react");
  const SelectContext = createContext<(value: string) => void>(() => {});
  return {
    Select: ({ children, onValueChange }: any) => (
      <SelectContext.Provider value={onValueChange}>
        <div>{children}</div>
      </SelectContext.Provider>
    ),
    SelectTrigger: ({ children, ...props }: any) => (
      <button type="button" {...props}>
        {children}
      </button>
    ),
    SelectValue: ({ placeholder }: any) => <span>{placeholder ?? null}</span>,
    SelectContent: ({ children }: any) => <div role="listbox">{children}</div>,
    SelectItem: ({ children, value }: any) => {
      const onValueChange = useContext(SelectContext);
      return (
        <div
          role="option"
          aria-selected={false}
          onClick={() => onValueChange(value)}
        >
          {children}
        </div>
      );
    },
  };
});

vi.mock("@/components/ui/table", () => ({
  Table: ({ children }: any) => <table>{children}</table>,
  TableBody: ({ children }: any) => <tbody>{children}</tbody>,
  TableCell: ({ children, ...props }: any) => <td {...props}>{children}</td>,
  TableHead: ({ children, ...props }: any) => <th {...props}>{children}</th>,
  TableHeader: ({ children }: any) => <thead>{children}</thead>,
  TableRow: ({ children, ...props }: any) => <tr {...props}>{children}</tr>,
}));

const failedLog: RequestLog = {
  requestId: "req-500",
  providerId: "provider-1",
  providerName: "Provider One",
  appType: "claude",
  model: "claude-sonnet-test",
  costMultiplier: "1",
  inputTokens: 120,
  outputTokens: 0,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  inputCostUsd: "0.000360",
  outputCostUsd: "0",
  cacheReadCostUsd: "0",
  cacheCreationCostUsd: "0",
  totalCostUsd: "0.000360",
  isStreaming: true,
  latencyMs: 30000,
  durationMs: 30500,
  statusCode: 500,
  createdAt: 1_710_000_000,
  dataSource: "proxy",
};

function renderTable() {
  return render(
    <RequestLogTable
      range={{ preset: "today" }}
      rangeLabel="Today"
      appType="all"
      refreshIntervalMs={0}
    />,
  );
}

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
    useRequestDetailMock.mockReset();
    useRequestDetailMock.mockImplementation(() => ({
      data: { ...failedLog, errorMessage: "upstream timeout" },
      isLoading: false,
    }));
    getRequestLogsMock.mockReset();
    getRequestLogsMock.mockResolvedValue({
      data: [failedLog],
      total: 1,
      page: 0,
      pageSize: 1000,
    });
    saveTextExportMock.mockReset();
    toastMock.success.mockReset();
    toastMock.warning.mockReset();
    toastMock.error.mockReset();
  });

  const mockSingleFailedRow = () => {
    useRequestLogsMock.mockImplementation(() => ({
      data: { data: [failedLog], total: 1, page: 0, pageSize: 20 },
      isLoading: false,
      isError: false,
    }));
  };

  it("opens the request detail dialog when a row is clicked", async () => {
    mockSingleFailedRow();
    renderTable();

    expect(screen.queryByText(/upstream timeout/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /claude-sonnet-test/ }));

    expect(await screen.findByText(/upstream timeout/)).toBeInTheDocument();
    expect(useRequestDetailMock).toHaveBeenCalledWith("req-500");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("opens the dialog from the keyboard and returns focus to the row on close", async () => {
    mockSingleFailedRow();
    renderTable();

    const row = screen.getByRole("button", { name: /claude-sonnet-test/ });
    row.focus();
    fireEvent.keyDown(row, { key: "Enter" });

    const dialog = await screen.findByRole("dialog");
    expect(await screen.findByText(/upstream timeout/)).toBeInTheDocument();

    fireEvent.keyDown(dialog, { key: "Escape" });

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(row);
    });
  });

  it("returns focus to the row when the close button is used", async () => {
    mockSingleFailedRow();
    renderTable();

    const row = screen.getByRole("button", { name: /claude-sonnet-test/ });
    row.focus();
    fireEvent.click(row);
    await screen.findByRole("dialog");

    fireEvent.click(screen.getByRole("button", { name: "common.close" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(row);
    });
  });

  it("keeps showing the list row when the detail query fails", async () => {
    mockSingleFailedRow();
    useRequestDetailMock.mockImplementation(() => ({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error("detail failed"),
    }));
    renderTable();

    fireEvent.click(screen.getByRole("button", { name: /claude-sonnet-test/ }));

    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("req-500");
    expect(dialog).not.toHaveTextContent("usage.requestNotFound");
  });

  it("opens the dialog with the space key", async () => {
    mockSingleFailedRow();
    renderTable();

    fireEvent.keyDown(
      screen.getByRole("button", { name: /claude-sonnet-test/ }),
      { key: " " },
    );

    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  it("shows the load error instead of the empty state when the query fails", () => {
    useRequestLogsMock.mockImplementation(() => ({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error("db busy"),
    }));
    renderTable();

    expect(screen.getByText(/db busy/)).toBeInTheDocument();
    expect(screen.getByText(/usage\.logsLoadFailed/)).toBeInTheDocument();
    expect(screen.queryByText("usage.noData")).not.toBeInTheDocument();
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

  it("exports the filtered logs as CSV through the native save dialog", async () => {
    mockSingleFailedRow();
    saveTextExportMock.mockResolvedValue("/tmp/logs.csv");
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="claude"
        providerName="Provider One"
        refreshIntervalMs={0}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /usage\.exportCsv/ }));

    await waitFor(() => expect(toastMock.success).toHaveBeenCalledTimes(1));
    expect(getRequestLogsMock).toHaveBeenCalledWith(
      expect.objectContaining({
        appType: "claude",
        providerName: "Provider One",
        startDate: expect.any(Number),
        endDate: expect.any(Number),
      }),
      0,
      1000,
    );
    const [defaultName, content] = saveTextExportMock.mock.calls[0];
    expect(defaultName).toMatch(/^cc-switch-request-logs-\d{8}_\d{6}\.csv$/);
    expect(content).toContain(",claude-sonnet-test,");
    expect(content.split("\r\n")).toHaveLength(3);
    expect(toastMock.error).not.toHaveBeenCalled();
  });

  it("does not report an error when the save dialog is cancelled", async () => {
    mockSingleFailedRow();
    saveTextExportMock.mockResolvedValue(null);
    renderTable();

    fireEvent.click(screen.getByRole("button", { name: /usage\.exportCsv/ }));

    await waitFor(() => expect(saveTextExportMock).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: /usage\.exportCsv/ }),
      ).not.toBeDisabled(),
    );
    expect(toastMock.error).not.toHaveBeenCalled();
    expect(toastMock.success).not.toHaveBeenCalled();
    expect(toastMock.warning).not.toHaveBeenCalled();
  });

  it("reports export failures", async () => {
    mockSingleFailedRow();
    saveTextExportMock.mockRejectedValue("disk full");
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => undefined);
    renderTable();

    fireEvent.click(screen.getByRole("button", { name: /usage\.exportCsv/ }));

    await waitFor(() => expect(toastMock.error).toHaveBeenCalledTimes(1));
    consoleError.mockRestore();
  });

  describe("status and search filters", () => {
    const lastLogsArgs = () =>
      useRequestLogsMock.mock.calls.at(-1)?.[0] as {
        filters: Record<string, unknown>;
        page: number;
      };

    const chooseStatus = (label: string) =>
      fireEvent.click(screen.getByRole("option", { name: label }));

    const searchInput = () =>
      screen.getByPlaceholderText("usage.searchLogsPlaceholder");

    afterEach(() => {
      vi.useRealTimers();
    });

    it("offers the status classes next to the exact codes", () => {
      renderTable();

      const options = screen
        .getAllByRole("option")
        .map((option) => option.textContent);
      expect(options).toEqual([
        "common.all",
        "usage.statusFilter.success",
        "usage.statusFilter.error",
        "usage.statusFilter.clientError",
        "usage.statusFilter.serverError",
        "200 OK",
        "400",
        "401",
        "429",
        "500",
      ]);
    });

    it("filters by status class instead of an exact code and resets the page", () => {
      renderTable();
      fireEvent.click(screen.getByRole("button", { name: "2" }));
      expect(lastLogsArgs().page).toBe(1);

      chooseStatus("usage.statusFilter.error");

      expect(lastLogsArgs().page).toBe(0);
      expect(lastLogsArgs().filters).toMatchObject({ statusClass: "error" });
      expect(lastLogsArgs().filters.statusCode).toBeUndefined();

      chooseStatus("429");
      expect(lastLogsArgs().filters).toMatchObject({ statusCode: 429 });
      expect(lastLogsArgs().filters.statusClass).toBeUndefined();

      chooseStatus("common.all");
      expect(lastLogsArgs().filters.statusCode).toBeUndefined();
      expect(lastLogsArgs().filters.statusClass).toBeUndefined();
    });

    it("passes the trimmed search term after a 300 ms pause and resets the page", () => {
      vi.useFakeTimers();
      renderTable();
      fireEvent.click(screen.getByRole("button", { name: "2" }));

      fireEvent.change(searchInput(), { target: { value: "  overloaded " } });
      act(() => {
        vi.advanceTimersByTime(299);
      });
      expect(lastLogsArgs().filters.search).toBeUndefined();
      expect(lastLogsArgs().page).toBe(1);

      act(() => {
        vi.advanceTimersByTime(1);
      });
      expect(lastLogsArgs().filters.search).toBe("overloaded");
      expect(lastLogsArgs().page).toBe(0);

      // Only the last value of a burst of typing is queried.
      fireEvent.change(searchInput(), { target: { value: "time" } });
      act(() => {
        vi.advanceTimersByTime(200);
      });
      fireEvent.change(searchInput(), { target: { value: "timeout" } });
      act(() => {
        vi.advanceTimersByTime(300);
      });
      const searches = useRequestLogsMock.mock.calls.map(
        ([args]) => (args as { filters: { search?: string } }).filters.search,
      );
      expect(searches).not.toContain("time");
      expect(lastLogsArgs().filters.search).toBe("timeout");

      fireEvent.change(searchInput(), { target: { value: "   " } });
      act(() => {
        vi.advanceTimersByTime(300);
      });
      expect(lastLogsArgs().filters.search).toBeUndefined();
    });

    it("exports with the status class and search term", async () => {
      vi.useFakeTimers();
      mockSingleFailedRow();
      saveTextExportMock.mockResolvedValue("/tmp/logs.csv");
      renderTable();

      chooseStatus("usage.statusFilter.serverError");
      fireEvent.change(searchInput(), { target: { value: "timeout" } });
      act(() => {
        vi.advanceTimersByTime(300);
      });
      vi.useRealTimers();

      fireEvent.click(screen.getByRole("button", { name: /usage\.exportCsv/ }));

      await waitFor(() => expect(toastMock.success).toHaveBeenCalledTimes(1));
      expect(getRequestLogsMock).toHaveBeenCalledWith(
        expect.objectContaining({
          statusClass: "server_error",
          search: "timeout",
          startDate: expect.any(Number),
          endDate: expect.any(Number),
        }),
        0,
        1000,
      );
      expect(getRequestLogsMock.mock.calls[0][0].statusCode).toBeUndefined();
    });
  });
});
