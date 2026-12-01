import { describe, expect, it } from "vitest";
import {
  isToolCheckDue,
  outdatedTools,
  summarizeHealth,
  TOOL_UPDATE_INTERVAL_MS,
} from "@/lib/health";
import type { DoctorCheck } from "@/lib/api/doctor";

const tool = (
  name: string,
  version: string | null,
  latest: string | null,
): never =>
  ({
    name,
    version,
    latest_version: latest,
    error: null,
    installed_but_broken: false,
    env_type: "native",
    wsl_distro: null,
  }) as never;

const check = (severity: DoctorCheck["severity"]): DoctorCheck => ({
  id: severity,
  category: "config",
  severity,
  code: "x",
  app: null,
  target: null,
  detail: null,
  fixes: [],
});

describe("health helpers (PLAT-F3 / PLAT-F5)", () => {
  it("counts only installed tools with a newer release", () => {
    expect(
      outdatedTools([
        tool("claude", "1.0.0", "1.1.0"),
        tool("codex", "2.0.0", "2.0.0"),
        tool("gemini", null, "3.0.0"),
        tool("grok", "1.0.0", null),
        null,
        undefined,
      ]),
    ).toEqual(["claude"]);
  });

  it("is due when never checked, after 24 h, or after a clock jump back", () => {
    const now = 1_000_000_000_000;
    expect(isToolCheckDue(null, now)).toBe(true);
    expect(isToolCheckDue(Number.NaN, now)).toBe(true);
    expect(isToolCheckDue(now - 1000, now)).toBe(false);
    expect(isToolCheckDue(now - TOOL_UPDATE_INTERVAL_MS, now)).toBe(true);
    expect(isToolCheckDue(now + 60_000, now)).toBe(true);
  });

  it("summarizes red / amber / blue / green", () => {
    expect(summarizeHealth(undefined, 0)).toEqual({
      level: "ok",
      problems: 0,
      toolUpdates: 0,
    });
    expect(summarizeHealth([check("info")], 2).level).toBe("info");
    expect(summarizeHealth([check("warning"), check("info")], 2)).toEqual({
      level: "warning",
      problems: 1,
      toolUpdates: 2,
    });
    expect(summarizeHealth([check("warning"), check("error")], 0)).toEqual({
      level: "error",
      problems: 2,
      toolUpdates: 0,
    });
  });
});
