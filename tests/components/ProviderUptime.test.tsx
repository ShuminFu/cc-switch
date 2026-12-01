import { beforeEach, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";
import { ProviderUptimeBar } from "@/components/providers/ProviderUptimeBar";
import { DigestUptime } from "@/components/activity/DigestUptime";
import { lastDates, localDate, uptimeTone } from "@/components/usage/UptimeBar";
import { mockCommand } from "../utils/mockCommand";

const wrap = (ui: React.ReactElement) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

describe("OB-07 provider uptime", () => {
  beforeEach(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  it("builds 30 local days ending today", () => {
    const days = lastDates(30, new Date(2026, 2, 5, 12));
    expect(days).toHaveLength(30);
    expect(days[29]).toBe("2026-03-05");
    expect(days[0]).toBe("2026-02-04");
    expect(localDate(new Date(2026, 0, 9))).toBe("2026-01-09");
    expect(uptimeTone(null)).toBe("bg-muted");
    expect(uptimeTone(99.5)).toBe("bg-emerald-500");
    expect(uptimeTone(50)).toBe("bg-red-500");
  });

  it("shows a 30-day bar on the provider card", async () => {
    const today = localDate(new Date());
    const calls = mockCommand("get_provider_uptime", [
      {
        providerId: "p1",
        uptimePct: 75,
        days: [{ date: today, success: 3, errors: 1, rateLimited: 0 }],
      },
    ]);
    wrap(<ProviderUptimeBar appId="claude" providerId="p1" />);
    expect(await screen.findByText("Uptime (30 days): 75.0%")).toBeTruthy();
    const bar = screen.getByRole("img", { name: "Uptime (30 days): 75.0%" });
    const segments = bar.querySelectorAll("span");
    expect(segments).toHaveLength(30);
    expect(segments[29].getAttribute("title")).toBe(
      `${today}: 75.0% of 4 requests (1 errors, 0 rate limited)`,
    );
    expect(segments[0].getAttribute("data-pct")).toBe("");
    expect(calls[0]).toEqual({ appType: "claude", days: 30 });
  });

  it("stays hidden for providers without proxied traffic", async () => {
    mockCommand("get_provider_uptime", []);
    const { container } = wrap(
      <ProviderUptimeBar appId="claude" providerId="p1" />,
    );
    await new Promise((r) => setTimeout(r, 20));
    expect(container.textContent).toBe("");
  });

  it("renders the uptime of a usage digest", () => {
    render(
      <DigestUptime
        payload={{
          uptime: [
            {
              app: "claude",
              providerId: "p1",
              providerName: "Backup",
              uptimePct: "92.5",
              requests: 40,
              days: [
                { date: "2026-11-08", pct: null },
                { date: "2026-11-09", pct: 92.5 },
              ],
            },
          ],
        }}
      />,
    );
    expect(
      screen.getByText("Backup (claude): 92.5% uptime, 40 requests"),
    ).toBeTruthy();
    expect(
      screen.getByTestId("digest-uptime").querySelectorAll("span[data-pct]"),
    ).toHaveLength(2);
  });
});
