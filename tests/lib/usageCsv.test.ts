import { describe, expect, it, vi } from "vitest";
import {
  buildRequestLogsCsv,
  collectRequestLogs,
  REQUEST_LOG_CSV_COLUMNS,
} from "@/lib/usageCsv";
import type { PaginatedLogs, RequestLog } from "@/types/usage";

const BOM = "\uFEFF";
const HEADER =
  "time,app,provider,requestModel,model,inputTokens,outputTokens," +
  "cacheReadTokens,cacheCreationTokens,totalCostUsd,latencyMs,firstTokenMs," +
  "statusCode,errorMessage,dataSource";

function makeLog(overrides: Partial<RequestLog> = {}): RequestLog {
  return {
    requestId: "req-1",
    providerId: "provider-1",
    providerName: "Provider One",
    appType: "claude",
    model: "claude-sonnet",
    requestModel: "claude-sonnet",
    costMultiplier: "1",
    inputTokens: 100,
    outputTokens: 20,
    cacheReadTokens: 5,
    cacheCreationTokens: 0,
    inputCostUsd: "0.0003",
    outputCostUsd: "0.0003",
    cacheReadCostUsd: "0",
    cacheCreationCostUsd: "0",
    totalCostUsd: "0.000600",
    isStreaming: false,
    latencyMs: 1234,
    firstTokenMs: 300,
    statusCode: 200,
    createdAt: 1_704_067_200,
    dataSource: "proxy",
    ...overrides,
  };
}

function dataLines(csv: string): string[] {
  return csv.slice(BOM.length).split("\r\n").slice(1, -1);
}

describe("buildRequestLogsCsv", () => {
  it("emits only the BOM and header row for empty input", () => {
    expect(buildRequestLogsCsv([])).toBe(`${BOM}${HEADER}\r\n`);
  });

  it("writes one CRLF-terminated row per log with ISO times and raw numbers", () => {
    const csv = buildRequestLogsCsv([makeLog()]);

    expect(csv.startsWith(BOM)).toBe(true);
    expect(csv.split("\r\n")).toHaveLength(3);
    expect(csv.endsWith("\r\n")).toBe(true);
    expect(dataLines(csv)).toEqual([
      "2024-01-01T00:00:00.000Z,claude,Provider One,claude-sonnet,claude-sonnet," +
        "100,20,5,0,0.000600,1234,300,200,,proxy",
    ]);
  });

  it("quotes fields containing commas, quotes and line breaks", () => {
    const csv = buildRequestLogsCsv([
      makeLog({ providerName: "Acme, Inc." }),
      makeLog({ errorMessage: 'upstream said "no"' }),
      makeLog({ errorMessage: "line one\nline two\r\nline three" }),
    ]);
    const body = csv.slice(BOM.length);

    expect(body).toContain(',"Acme, Inc.",');
    expect(body).toContain(',"upstream said ""no""",');
    expect(body).toContain(',"line one\nline two\r\nline three",');
  });

  it("neutralizes formula-like text cells but not numeric cells", () => {
    const csv = buildRequestLogsCsv([
      makeLog({
        providerName: "=SUM(1)",
        requestModel: "+1",
        model: "@x",
        errorMessage: "-1",
        dataSource: "\tcmd",
        totalCostUsd: "-0.5",
        latencyMs: -1,
      }),
    ]);
    const [row] = dataLines(csv);

    expect(row).toBe(
      "2024-01-01T00:00:00.000Z,claude,'=SUM(1),'+1,'@x," +
        "100,20,5,0,-0.5,-1,300,200,'-1,'\tcmd",
    );
  });

  it("guards non-numeric values that appear in numeric columns", () => {
    const csv = buildRequestLogsCsv([makeLog({ totalCostUsd: "=1+1" })]);

    expect(dataLines(csv)[0]).toContain(",'=1+1,");
  });

  it("leaves missing optional fields empty", () => {
    const csv = buildRequestLogsCsv([
      makeLog({
        providerName: undefined,
        requestModel: undefined,
        firstTokenMs: undefined,
        dataSource: undefined,
      }),
    ]);

    expect(dataLines(csv)[0]).toBe(
      "2024-01-01T00:00:00.000Z,claude,provider-1,,claude-sonnet," +
        "100,20,5,0,0.000600,1234,,200,,proxy",
    );
  });

  it("falls back to the provider id when the provider name is blank", () => {
    const csv = buildRequestLogsCsv([makeLog({ providerName: "" })]);

    expect(dataLines(csv)[0]).toContain(",claude,provider-1,");
  });

  it("supports a custom column subset", () => {
    const columns = REQUEST_LOG_CSV_COLUMNS.filter((c) =>
      ["model", "statusCode"].includes(c.header),
    );

    expect(buildRequestLogsCsv([makeLog()], columns)).toBe(
      `${BOM}model,statusCode\r\nclaude-sonnet,200\r\n`,
    );
  });
});

describe("collectRequestLogs", () => {
  function pagedSource(total: number) {
    const all = Array.from({ length: total }, (_, i) =>
      makeLog({ requestId: `req-${i}` }),
    );
    return vi.fn(
      async (page: number, pageSize: number): Promise<PaginatedLogs> => ({
        data: all.slice(page * pageSize, (page + 1) * pageSize),
        total,
        page,
        pageSize,
      }),
    );
  }

  it("stops after a short page", async () => {
    const fetchPage = pagedSource(25);

    const result = await collectRequestLogs(fetchPage, { pageSize: 10 });

    expect(result.rows).toHaveLength(25);
    expect(result.truncated).toBe(false);
    expect(fetchPage.mock.calls.map(([page]) => page)).toEqual([0, 1, 2]);
  });

  it("stops once the reported total is reached", async () => {
    const fetchPage = pagedSource(20);

    const result = await collectRequestLogs(fetchPage, { pageSize: 10 });

    expect(result.rows).toHaveLength(20);
    expect(result.truncated).toBe(false);
    expect(fetchPage).toHaveBeenCalledTimes(2);
  });

  it("caps the collected rows and reports truncation", async () => {
    const fetchPage = pagedSource(35);

    const result = await collectRequestLogs(fetchPage, {
      pageSize: 10,
      maxRows: 20,
    });

    expect(result.rows).toHaveLength(20);
    expect(result.rows[19].requestId).toBe("req-19");
    expect(result.truncated).toBe(true);
    expect(fetchPage).toHaveBeenCalledTimes(2);
  });
});
