// UX-06: request log details, filters, export content and stable paging.
import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import {
  buildRequestLogExport,
  REQUEST_LOG_EXPORT_COLUMNS,
} from "@/components/usage/requestLogExport";
import type { LogFilters, RequestLog } from "@/types/usage";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const toast = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast }));

function makeLog(i: number, extra: Partial<RequestLog> = {}): RequestLog {
  return {
    requestId: `req-${i}`,
    providerId: "p1",
    providerName: "Relay",
    appType: "claude",
    model: `model-${i}`,
    costMultiplier: "1",
    inputTokens: 10,
    outputTokens: 5,
    cacheReadTokens: 0,
    cacheCreationTokens: 0,
    inputCostUsd: "0.01",
    outputCostUsd: "0.02",
    cacheReadCostUsd: "0",
    cacheCreationCostUsd: "0",
    totalCostUsd: "0.03",
    isStreaming: false,
    latencyMs: 1200,
    statusCode: 200,
    createdAt: 1_700_000_000 + i,
    dataSource: "proxy",
    ...extra,
  };
}

type LogsRequest = { filters: LogFilters; page: number; pageSize: number };

let allLogs: RequestLog[];
let requests: LogsRequest[];
let delayPage: number | null;
let releaseDelayed: (() => void) | null;
let saved: { defaultName: string; content: string }[];

beforeEach(() => {
  allLogs = Array.from({ length: 45 }, (_, i) => makeLog(i));
  requests = [];
  delayPage = null;
  releaseDelayed = null;
  saved = [];
  toast.success.mockReset();
  toast.error.mockReset();
  window.sessionStorage.clear();
  server.use(
    http.post("http://tauri.local/get_request_logs", async ({ request }) => {
      const body = (await request.json()) as LogsRequest;
      requests.push(body);
      if (body.page === delayPage) {
        await new Promise<void>((resolve) => {
          releaseDelayed = resolve;
        });
      }
      const start = body.page * body.pageSize;
      return HttpResponse.json({
        data: allLogs.slice(start, start + body.pageSize),
        total: allLogs.length,
        page: body.page,
        pageSize: body.pageSize,
      });
    }),
    http.post("http://tauri.local/get_request_detail", async ({ request }) => {
      const { requestId } = (await request.json()) as { requestId: string };
      return HttpResponse.json(
        allLogs.find((l) => l.requestId === requestId) ?? null,
      );
    }),
    http.post(
      "http://tauri.local/save_request_log_export",
      async ({ request }) => {
        const body = (await request.json()) as {
          defaultName: string;
          content: string;
        };
        saved.push(body);
        return HttpResponse.json(`/tmp/${body.defaultName}`);
      },
    ),
  );
});

function renderTable() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="today"
        refreshIntervalMs={0}
      />
    </QueryClientProvider>,
  );
}

describe("RequestLogTable (UX-06)", () => {
  it("opens the request details on row click and on Enter", async () => {
    renderTable();
    const rows = await screen.findAllByTestId("request-log-row");
    fireEvent.click(rows[0]);
    const dialog = await screen.findByRole("dialog", {
      name: "usage.requestDetail",
    });
    expect(await within(dialog).findByText("req-0")).toBeInTheDocument();
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    rows[1].focus();
    fireEvent.keyDown(rows[1], { key: "Enter" });
    const second = await screen.findByRole("dialog", {
      name: "usage.requestDetail",
    });
    expect(await within(second).findByText("req-1")).toBeInTheDocument();
  });

  it("filters by a free status code and keeps the filter across remounts", async () => {
    const view = renderTable();
    await screen.findAllByTestId("request-log-row");
    fireEvent.change(screen.getByLabelText("usage.statusCode"), {
      target: { value: "418" },
    });
    await waitFor(() => expect(requests.at(-1)?.filters.statusCode).toBe(418));
    // partial input does not query
    fireEvent.change(screen.getByLabelText("usage.statusCode"), {
      target: { value: "5" },
    });
    expect(requests.at(-1)?.filters.statusCode).toBe(418);

    // navigating away and back keeps the filter (session-persisted)
    fireEvent.change(screen.getByLabelText("usage.statusCode"), {
      target: { value: "503" },
    });
    await waitFor(() => expect(requests.at(-1)?.filters.statusCode).toBe(503));
    view.unmount();
    requests = [];
    renderTable();
    await screen.findAllByTestId("request-log-row");
    expect(requests[0].filters.statusCode).toBe(503);
    expect(screen.getByLabelText("usage.statusCode")).toHaveValue("503");
  });

  it("filters by status class (persisted filter restored on mount)", async () => {
    window.sessionStorage.setItem(
      "usage.filters.logStatus",
      JSON.stringify({ statusClass: "error" }),
    );
    renderTable();
    await screen.findAllByTestId("request-log-row");
    expect(requests[0].filters.statusClass).toBe("error");
  });

  it("does not blank the table while the next page loads", async () => {
    renderTable();
    await screen.findAllByTestId("request-log-row");
    expect(screen.getByText("model-0")).toBeInTheDocument();

    delayPage = 1;
    fireEvent.click(screen.getByRole("button", { name: "a11y.next" }));
    await waitFor(() => expect(releaseDelayed).not.toBeNull());
    // page 2 is in flight: page 1 stays on screen, no loading skeleton
    expect(screen.getByText("model-0")).toBeInTheDocument();
    expect(screen.getAllByTestId("request-log-row")).toHaveLength(20);

    releaseDelayed?.();
    expect(await screen.findByText("model-20")).toBeInTheDocument();
    expect(screen.queryByText("model-0")).toBeNull();
  });

  it("exports every row of the filtered range, not just the visible page", async () => {
    renderTable();
    await screen.findAllByTestId("request-log-row");
    fireEvent.change(screen.getByLabelText("usage.statusCode"), {
      target: { value: "200" },
    });
    fireEvent.click(
      screen.getAllByRole("button", { name: "usage.exportAs" })[0],
    );
    await waitFor(() => expect(saved).toHaveLength(1));

    const exportRequests = requests.filter((r) => r.pageSize === 500);
    expect(exportRequests[0].filters.statusCode).toBe(200);
    expect(exportRequests[0].filters.startDate).toEqual(expect.any(Number));
    expect(exportRequests[0].filters.endDate).toEqual(expect.any(Number));

    expect(saved[0].defaultName).toMatch(/^request-logs-.*\.csv$/);
    const lines = saved[0].content.trimEnd().split("\r\n");
    expect(lines[0]).toBe(REQUEST_LOG_EXPORT_COLUMNS.join(","));
    expect(lines).toHaveLength(46); // header + 45 rows (3 pages of 20 on screen)
    expect(toast.success).toHaveBeenCalledWith("usage.exportDone");
  });

  it("a cancelled save dialog is silent", async () => {
    server.use(
      http.post("http://tauri.local/save_request_log_export", () =>
        HttpResponse.json(null),
      ),
    );
    renderTable();
    await screen.findAllByTestId("request-log-row");
    fireEvent.click(
      screen.getAllByRole("button", { name: "usage.exportAs" })[1],
    );
    await waitFor(() =>
      expect(requests.some((r) => r.pageSize === 500)).toBe(true),
    );
    await new Promise((r) => setTimeout(r, 20));
    expect(toast.success).not.toHaveBeenCalled();
    expect(toast.error).not.toHaveBeenCalled();
  });
});

describe("buildRequestLogExport (UX-06)", () => {
  const logs = [
    makeLog(1, { errorMessage: 'upstream said "no", retry' }),
    makeLog(2, { statusCode: 500, providerName: "=HYPERLINK(1)" }),
  ];

  it("writes RFC 4180 CSV with an ISO timestamp", () => {
    const csv = buildRequestLogExport(logs, "csv");
    const lines = csv.split("\r\n");
    expect(lines[0].split(",")).toEqual([...REQUEST_LOG_EXPORT_COLUMNS]);
    expect(lines[1]).toContain(new Date(1_700_000_001_000).toISOString());
    expect(lines[1]).toContain('"upstream said ""no"", retry"');
    // spreadsheet formulas are neutralised
    expect(lines[2]).toContain("'=HYPERLINK(1)");
    expect(lines[2]).not.toContain(",=HYPERLINK");
  });

  it("writes JSON rows with the same columns", () => {
    const rows = JSON.parse(buildRequestLogExport(logs, "json"));
    expect(rows).toHaveLength(2);
    expect(Object.keys(rows[0])).toEqual([...REQUEST_LOG_EXPORT_COLUMNS]);
    expect(rows[1].statusCode).toBe(500);
    expect(rows[0].errorMessage).toBe('upstream said "no", retry');
  });
});
