import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import type { RequestLog, UsageRangeSelection } from "@/types/usage";

const useRequestLogsMock = vi.hoisted(() => vi.fn());
const useRequestDetailMock = vi.hoisted(() => vi.fn());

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

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, ...props }: any) => (
    <button {...props}>{children}</button>
  ),
}));

vi.mock("@/components/ui/input", () => ({
  Input: (props: any) => <input {...props} />,
}));

vi.mock("@/components/ui/select", () => ({
  Select: ({ children }: any) => <div>{children}</div>,
  SelectTrigger: ({ children, ...props }: any) => (
    <button type="button" {...props}>
      {children}
    </button>
  ),
  SelectValue: ({ placeholder }: any) => <span>{placeholder ?? null}</span>,
  SelectContent: () => null,
  SelectItem: () => null,
}));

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
});
