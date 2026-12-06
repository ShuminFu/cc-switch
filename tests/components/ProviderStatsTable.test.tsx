import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderStatsTable } from "@/components/usage/ProviderStatsTable";
import type { ProviderStats, UsageRangeSelection } from "@/types/usage";

const useProviderStatsMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, fallback?: string) =>
      typeof fallback === "string" ? fallback : key,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

vi.mock("@/lib/query/usage", () => ({
  useProviderStats: (...args: unknown[]) => useProviderStatsMock(...args),
}));

const range: UsageRangeSelection = { preset: "today" };

const sampleStats: ProviderStats[] = [
  {
    providerId: "p1",
    providerName: "Provider One",
    requestCount: 12,
    totalTokens: 3456,
    totalCost: "0.1234",
    successRate: 91.5,
    avgLatencyMs: 420,
  },
];

const renderTable = () =>
  render(
    <ProviderStatsTable range={range} appType="all" refreshIntervalMs={0} />,
  );

describe("ProviderStatsTable", () => {
  beforeEach(() => {
    useProviderStatsMock.mockReset();
  });

  it("renders error with retry", () => {
    const refetch = vi.fn(() => Promise.resolve());
    useProviderStatsMock.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: "db locked",
      refetch,
    });

    renderTable();

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("usage.queryFailed");
    expect(alert).toHaveTextContent("db locked");
    // No empty table masquerading as "no data".
    expect(screen.queryByRole("table")).not.toBeInTheDocument();

    fireEvent.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("keeps data and shows stale note on refetch error", () => {
    useProviderStatsMock.mockReturnValue({
      data: sampleStats,
      isLoading: false,
      isError: true,
      error: new Error("db locked"),
      refetch: vi.fn(),
    });

    renderTable();

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByText("Provider One")).toBeInTheDocument();
    const note = screen.getByRole("status");
    expect(note).toHaveTextContent("usage.staleData");
    expect(note).toHaveAttribute("title", "db locked");
  });

  it("renders rows without error UI when the query succeeds", () => {
    useProviderStatsMock.mockReturnValue({
      data: sampleStats,
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    });

    renderTable();

    expect(screen.getByText("Provider One")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("uses a theme-aware skeleton while loading", () => {
    useProviderStatsMock.mockReturnValue({
      data: undefined,
      isLoading: true,
      isError: false,
      error: null,
      refetch: vi.fn(),
    });

    const { container } = renderTable();

    const skeleton = container.querySelector(".animate-pulse");
    expect(skeleton).toHaveClass("bg-muted");
    expect(skeleton).not.toHaveClass("bg-gray-100");
  });
});
