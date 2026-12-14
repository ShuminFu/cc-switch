import { render, screen } from "@testing-library/react";
import i18n from "i18next";
import { afterEach, describe, expect, it, vi } from "vitest";
import { RequestDetailPanel } from "@/components/usage/RequestDetailPanel";
import type { RequestLog } from "@/types/usage";

const request: RequestLog = {
  requestId: "req-1",
  providerId: "p1",
  providerName: "Provider",
  appType: "claude",
  model: "model-a",
  costMultiplier: "1",
  inputTokens: 10,
  outputTokens: 5,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  inputCostUsd: "0",
  outputCostUsd: "0",
  cacheReadCostUsd: "0",
  cacheCreationCostUsd: "0",
  totalCostUsd: "0",
  isStreaming: false,
  latencyMs: 100,
  statusCode: 200,
  createdAt: 1_700_000_000,
};

vi.mock("@/lib/query/usage", () => ({
  useRequestDetail: () => ({ data: request, isLoading: false }),
}));

describe("RequestDetailPanel", () => {
  afterEach(async () => {
    vi.restoreAllMocks();
    await i18n.changeLanguage("zh");
  });

  it("formats the request time with the ja-JP locale when the UI is Japanese", async () => {
    await i18n.changeLanguage("ja");
    const toLocaleStringSpy = vi.spyOn(Date.prototype, "toLocaleString");

    render(<RequestDetailPanel requestId="req-1" onClose={() => {}} />);

    expect(screen.getByText("req-1")).toBeInTheDocument();
    expect(toLocaleStringSpy).toHaveBeenCalledWith("ja-JP");
  });
});
