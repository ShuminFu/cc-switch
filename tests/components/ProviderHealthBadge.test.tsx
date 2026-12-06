import { render, screen } from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ProviderHealthBadge } from "@/components/providers/ProviderHealthBadge";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import type { CircuitBreakerStats } from "@/types/proxy";

const stats = (
  overrides: Partial<CircuitBreakerStats> = {},
): CircuitBreakerStats => ({
  state: "closed",
  consecutiveFailures: 0,
  consecutiveSuccesses: 0,
  totalRequests: 0,
  failedRequests: 0,
  ...overrides,
});

describe("ProviderHealthBadge", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  it("keeps the consecutive-failures tooltip when no breaker stats are provided", () => {
    render(<ProviderHealthBadge consecutiveFailures={2} isHealthy />);

    expect(screen.getByText("Degraded").parentElement).toHaveAttribute(
      "title",
      "2 consecutive failures",
    );
  });

  it("appends the open breaker state and failed/total requests", () => {
    render(
      <ProviderHealthBadge
        consecutiveFailures={4}
        isHealthy={false}
        stats={stats({
          state: "open",
          consecutiveFailures: 4,
          totalRequests: 9,
          failedRequests: 5,
        })}
      />,
    );

    expect(screen.getByText("Circuit Open").parentElement).toHaveAttribute(
      "title",
      "4 consecutive failures\nCircuit breaker: Open\nFailed requests: 5/9",
    );
  });

  it("describes a half-open breaker as probing", () => {
    render(
      <ProviderHealthBadge
        consecutiveFailures={0}
        isHealthy
        stats={stats({ state: "half_open", totalRequests: 3 })}
      />,
    );

    expect(screen.getByText("Operational").parentElement).toHaveAttribute(
      "title",
      "0 consecutive failures\nCircuit breaker: Half-open (probing)\nFailed requests: 0/3",
    );
  });

  it("ships breaker tooltip translations for every locale", () => {
    for (const locale of [en, zh, zhTW, ja]) {
      expect(locale.health.breakerState.closed).toBeTruthy();
      expect(locale.health.breakerState.open).toBeTruthy();
      expect(locale.health.breakerState.halfOpen).toBeTruthy();
      expect(locale.health.requestsFailed).toContain("{{failed}}");
      expect(locale.health.requestsFailed).toContain("{{total}}");
    }
  });
});
