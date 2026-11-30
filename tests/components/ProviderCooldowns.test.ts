import { describe, expect, it } from "vitest";
import { cooldownSecondsLeft } from "@/components/proxy/routing/ProviderCooldowns";
import type { CooldownView } from "@/types/routing";

const view = (untilEpochMs: number): CooldownView => ({
  providerId: "a",
  kind: "rate_limited",
  remainingSecs: 30,
  untilEpochMs,
  source: "retry-after: 30",
});

describe("cooldownSecondsLeft (CCS-704)", () => {
  it("counts down to the cooldown end and never goes negative", () => {
    expect(cooldownSecondsLeft(view(30_000), 0)).toBe(30);
    expect(cooldownSecondsLeft(view(30_000), 29_100)).toBe(1);
    expect(cooldownSecondsLeft(view(30_000), 45_000)).toBe(0);
  });
});
