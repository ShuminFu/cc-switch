import { beforeEach, describe, expect, it, vi } from "vitest";
import type { TFunction } from "i18next";

const usageApi = vi.hoisted(() => ({ testScript: vi.fn() }));
const subscriptionApi = vi.hoisted(() => ({
  getQuota: vi.fn(),
  getBalance: vi.fn(),
  getCodingPlanQuota: vi.fn(),
}));
const copilot = vi.hoisted(() => ({
  copilotGetUsage: vi.fn(),
  copilotGetUsageForAccount: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ usageApi }));
vi.mock("@/lib/api/subscription", () => ({ subscriptionApi }));
vi.mock("@/lib/api/copilot", () => copilot);

import { usageTestAdapterFor } from "@/components/usage/usageTestAdapters";
import { usageKeys } from "@/lib/query/usage";
import type { Provider, UsageScript } from "@/types";

const t = ((key: string) => key) as unknown as TFunction;
const provider = { id: "p1", name: "P", settingsConfig: {} } as Provider;
const script = {
  enabled: true,
  language: "javascript",
  code: "return 1",
  timeout: 10,
} as UsageScript;
const ctx = (over: Partial<UsageScript> = {}, meta?: Provider["meta"]) => ({
  provider: { ...provider, meta },
  appId: "claude" as const,
  script: { ...script, ...over },
  credentials: { apiKey: "sk-provider", baseUrl: "https://provider.example" },
  t,
});

describe("usage test adapters (REF-23)", () => {
  beforeEach(() => {
    [
      usageApi.testScript,
      ...Object.values(subscriptionApi),
      ...Object.values(copilot),
    ].forEach((fn) => fn.mockReset());
  });

  it("custom/general scripts run in the backend and cache the usage result", async () => {
    const result = {
      success: true,
      data: [{ planName: "Pro", remaining: 5, unit: "USD" }],
    };
    usageApi.testScript.mockResolvedValue(result);
    const outcome = await usageTestAdapterFor("general")(ctx({ apiKey: "k" }));
    expect(usageApi.testScript).toHaveBeenCalledWith(
      "p1",
      "claude",
      "return 1",
      10,
      "k",
      undefined,
      undefined,
      undefined,
      "general",
    );
    expect(outcome).toEqual({
      ok: true,
      summary: expect.stringContaining("Pro"),
      cache: { key: usageKeys.script("p1", "claude"), data: result },
    });
  });

  it("an empty or failed script result is a failure with the backend error", async () => {
    usageApi.testScript.mockResolvedValue({ success: false, error: "boom" });
    expect(await usageTestAdapterFor("custom")(ctx())).toEqual({
      ok: false,
      error: "boom",
    });
    usageApi.testScript.mockResolvedValue({ success: true, data: [] });
    expect(await usageTestAdapterFor("custom")(ctx())).toEqual({
      ok: false,
      error: undefined,
    });
  });

  it("official subscription caches the quota under the subscription key", async () => {
    const quota = { success: true, tiers: [{ name: "5h", utilization: 41.6 }] };
    subscriptionApi.getQuota.mockResolvedValue(quota);
    expect(await usageTestAdapterFor("official_subscription")(ctx())).toEqual({
      ok: true,
      summary: "5h: 42%",
      cache: { key: ["subscription", "quota", "claude"], data: quota },
    });
  });

  it("balance queries use the provider's own credentials", async () => {
    subscriptionApi.getBalance.mockResolvedValue({
      success: false,
      error: "401",
    });
    expect(await usageTestAdapterFor("balance")(ctx())).toEqual({
      ok: false,
      error: "401",
    });
    expect(subscriptionApi.getBalance).toHaveBeenCalledWith(
      "https://provider.example",
      "sk-provider",
    );
  });

  it("token plan picks credentials per coding-plan provider and converts tiers to usage", async () => {
    subscriptionApi.getCodingPlanQuota.mockResolvedValue({
      success: true,
      tiers: [{ name: "weekly", utilization: 30 }],
    });
    const outcome = await usageTestAdapterFor("token_plan")(
      ctx({
        codingPlanProvider: "zenmux",
        baseUrl: "https://zen",
        apiKey: "zk",
      }),
    );
    expect(subscriptionApi.getCodingPlanQuota).toHaveBeenLastCalledWith(
      "https://zen",
      "zk",
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
    );
    expect(outcome).toEqual({
      ok: true,
      summary: "weekly: 30%",
      cache: {
        key: usageKeys.script("p1", "claude"),
        data: {
          success: true,
          data: [
            {
              planName: "weekly",
              remaining: 70,
              total: 100,
              used: 30,
              unit: "%",
            },
          ],
        },
      },
    });

    await usageTestAdapterFor("token_plan")(
      ctx({
        codingPlanProvider: "volcengine",
        accessKeyId: "AK",
        secretAccessKey: "SK",
      }),
    );
    expect(subscriptionApi.getCodingPlanQuota).toHaveBeenLastCalledWith(
      "https://provider.example",
      "sk-provider",
      "AK",
      "SK",
      undefined,
      undefined,
      undefined,
    );

    await usageTestAdapterFor("token_plan")(
      ctx({
        codingPlanProvider: "zhipu_team",
        teamOrganizationId: "org",
        teamProjectId: "prj",
      }),
    );
    expect(subscriptionApi.getCodingPlanQuota).toHaveBeenLastCalledWith(
      "https://provider.example",
      "sk-provider",
      undefined,
      undefined,
      "zhipu_team",
      "org",
      "prj",
    );
  });

  it("GitHub Copilot reports premium interactions for the bound account", async () => {
    copilot.copilotGetUsageForAccount.mockResolvedValue({
      copilot_plan: "pro",
      quota_reset_date: "2026-12-01",
      quota_snapshots: {
        premium_interactions: { remaining: 250, entitlement: 300 },
      },
    });
    const outcome = await usageTestAdapterFor("github_copilot")(
      ctx(
        {},
        {
          authBinding: {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: "acc-1",
          },
        },
      ),
    );
    expect(copilot.copilotGetUsageForAccount).toHaveBeenCalledWith("acc-1");
    expect(copilot.copilotGetUsage).not.toHaveBeenCalled();
    expect(outcome.ok && outcome.cache.data).toEqual({
      success: true,
      data: [
        {
          planName: "pro",
          remaining: 250,
          total: 300,
          used: 50,
          unit: "usageScript.premiumRequests",
        },
      ],
    });
  });
});
