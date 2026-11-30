import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  DEFAULT_PROMPT_CACHING,
  PromptCachingField,
} from "@/components/providers/forms/PromptCachingField";
import type { ProviderStats } from "@/types/usage";

const providerStats: ProviderStats[] = [
  {
    providerId: "p1",
    providerName: "Cached Provider",
    requestCount: 3,
    totalTokens: 100,
    totalCost: "0.1",
    successRate: 100,
    avgLatencyMs: 200,
    cacheHitRate: 0.625,
  },
];

vi.mock("@/lib/query/usage", () => ({
  useProviderStats: () => ({ data: providerStats, isLoading: false }),
}));

import { ProviderStatsTable } from "@/components/usage/ProviderStatsTable";

describe("prompt caching field (CCS-710)", () => {
  it("is off by default and enables the default policy", () => {
    const onChange = vi.fn();
    render(<PromptCachingField value={undefined} onChange={onChange} />);
    const toggle = screen.getByRole("switch", {
      name: "providerForm.promptCaching.title",
    });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(screen.queryByText("providerForm.promptCaching.ttl")).toBeNull();
    fireEvent.click(toggle);
    expect(onChange).toHaveBeenCalledWith(DEFAULT_PROMPT_CACHING);
  });

  it("edits TTL, breakpoints and turns; turning off clears it", () => {
    const onChange = vi.fn();
    render(
      <PromptCachingField value={DEFAULT_PROMPT_CACHING} onChange={onChange} />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.promptCaching.ttl1h" }),
    );
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_PROMPT_CACHING,
      ttl: "1h",
    });
    fireEvent.click(
      screen.getByRole("checkbox", {
        name: "providerForm.promptCaching.tools",
      }),
    );
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_PROMPT_CACHING,
      cacheTools: false,
    });
    const turns = screen.getByRole("group", {
      name: "providerForm.promptCaching.lastTurns",
    });
    fireEvent.click(turns.querySelector("button")!);
    expect(onChange).toHaveBeenLastCalledWith({
      ...DEFAULT_PROMPT_CACHING,
      cacheLastTurns: 0,
    });
    fireEvent.click(
      screen.getByRole("switch", { name: "providerForm.promptCaching.title" }),
    );
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });
});

describe("provider stats cache hit rate column (CCS-710)", () => {
  it("shows the hit rate as a percentage", () => {
    render(
      <ProviderStatsTable
        range={{ preset: "today" } as never}
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByText("usage.cacheHitRate")).toBeInTheDocument();
    expect(screen.getByText("62.5%")).toBeInTheDocument();
  });
});
