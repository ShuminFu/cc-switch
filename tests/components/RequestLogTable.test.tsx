import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import type { RequestLog, UsageRangeSelection } from "@/types/usage";

const useRequestLogsMock = vi.hoisted(() => vi.fn());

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

    expect(screen.getByText("200")).toHaveClass(
      "text-green-600",
      "dark:text-green-400",
    );
    expect(screen.getByText("502")).toHaveClass(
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
});
