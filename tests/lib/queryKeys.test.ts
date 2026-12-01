import { describe, expect, it } from "vitest";
import { queryKeys } from "@/lib/query/keys";
import { usageKeys } from "@/lib/query/usage";

const isPrefix = (prefix: readonly unknown[], key: readonly unknown[]) =>
  prefix.every((part, i) => Object.is(part, key[i]));

describe("queryKeys (REF-03)", () => {
  it("keeps the values of the literals it replaced", () => {
    expect(queryKeys.sessionMessages("p", "/s", true)).toEqual([
      "sessionMessages",
      "p",
      "/s",
      true,
    ]);
    expect(queryKeys.sessionScanIssues(5)).toEqual(["sessionScanIssues", 5]);
    expect(queryKeys.profileStatusFor("codex")).toEqual([
      "profileStatus",
      "codex",
    ]);
    expect(queryKeys.appProxyConfig("claude")).toEqual([
      "appProxyConfig",
      "claude",
    ]);
    expect(queryKeys.routingStrategy("codex")).toEqual([
      "routingStrategy",
      "codex",
    ]);
    expect(queryKeys.rateLimitCooldowns("codex")).toEqual([
      "rateLimitCooldowns",
      "codex",
    ]);
    expect(queryKeys.liveConfigBackups("gemini")).toEqual([
      "liveConfig",
      "backups",
      "gemini",
    ]);
    expect(queryKeys.liveConfigActivity).toEqual(["liveConfig", "activity"]);
    expect(queryKeys.skillsSh("q", 20, 40)).toEqual([
      "skills",
      "skillssh",
      "q",
      20,
      40,
    ]);
    expect(queryKeys.codexOauthQuota(null)).toEqual([
      "codex_oauth",
      "quota",
      "default",
    ]);
    expect(queryKeys.copilotQuota("acc")).toEqual(["copilot", "quota", "acc"]);
    expect(queryKeys.crossDeviceUsage(30)).toEqual(["cross-device-usage", 30]);
    expect(queryKeys.remoteSnapshots("s3")).toEqual(["remote-snapshots", "s3"]);
    expect(usageKeys.rollupTimezone).toEqual(["usage", "rollupTimezone"]);
    expect(usageKeys.dataSources).toEqual(["usage", "data-sources"]);
  });

  it("prefix keys still match the keys they invalidate", () => {
    expect(
      isPrefix(
        queryKeys.sessionMessagesFor("p", "/s"),
        queryKeys.sessionMessages("p", "/s", false),
      ),
    ).toBe(true);
    for (const key of [
      queryKeys.liveConfigActivity,
      queryKeys.liveConfigBackups("claude"),
      queryKeys.liveConfigExternalEdits("claude"),
      queryKeys.liveConfigSwitchPreview("claude", "p1"),
    ]) {
      expect(isPrefix(queryKeys.liveConfigAll, key)).toBe(true);
    }
    expect(
      isPrefix(queryKeys.crossDeviceUsageAll, queryKeys.crossDeviceUsage(7)),
    ).toBe(true);
    expect(isPrefix(queryKeys.omoAll, queryKeys.omoCurrentProviderId)).toBe(
      true,
    );
    expect(isPrefix(queryKeys.omoSlimAll, queryKeys.omoSlimProviderCount)).toBe(
      true,
    );
    expect(
      isPrefix(queryKeys.providersAll, queryKeys.providers("claude")),
    ).toBe(true);
    expect(isPrefix(usageKeys.all, usageKeys.rollupTimezone)).toBe(true);
  });
});
