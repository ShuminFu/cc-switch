import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DataQualityPanel } from "@/components/usage/DataQualityPanel";

const useDataQualityMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: unknown) =>
      typeof opts === "object" && opts ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

vi.mock("@/lib/query/usageInsights", () => ({
  useDataQuality: (...args: unknown[]) => useDataQualityMock(...args),
}));

describe("DataQualityPanel", () => {
  it("lists unpriced models, dedup hits and sync errors", () => {
    useDataQualityMock.mockReturnValue({
      isLoading: false,
      isError: false,
      data: {
        unpricedModels: [
          {
            model: "mystery-1",
            requestCount: 4,
            totalTokens: 100,
            lastSeenAt: 1,
          },
        ],
        dedupBySource: [
          { dataSource: "session_log", totalRows: 10, supersededRows: 3 },
        ],
        syncSources: [
          {
            source: "codex",
            lastRunAt: 1_700_000_000,
            lastSuccessAt: null,
            lastFileSyncedAt: 1_700_000_000,
            trackedFiles: 2,
            imported: 0,
            filesScanned: 2,
            errorCount: 1,
            errors: ["rollout.jsonl: bad json"],
          },
          {
            source: "gemini",
            lastRunAt: null,
            lastSuccessAt: null,
            lastFileSyncedAt: null,
            trackedFiles: 0,
            imported: 0,
            filesScanned: 0,
            errorCount: 0,
            errors: [],
          },
        ],
        lastProxyRequestAt: null,
      },
    });
    render(<DataQualityPanel range={{ preset: "7d" }} refreshIntervalMs={0} />);
    expect(screen.getByText("mystery-1")).toBeInTheDocument();
    expect(
      screen.getByText(/dedupCounts.*"superseded":3.*"total":10/),
    ).toBeInTheDocument();
    const codex = screen.getByTestId("sync-codex");
    expect(
      within(codex).getByText("rollout.jsonl: bad json"),
    ).toBeInTheDocument();
    expect(within(codex).getByText(/quality\.errors/)).toBeInTheDocument();
    const gemini = screen.getByTestId("sync-gemini");
    expect(within(gemini).getAllByText(/usage\.never/)).toHaveLength(2);
  });
});
