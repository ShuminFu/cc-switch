import type { TFunction } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { describeLiveCleanup, notifyLiveCleanup } from "@/utils/liveCleanup";

const toastInfo = vi.fn();
vi.mock("sonner", () => ({
  toast: { info: (...args: unknown[]) => toastInfo(...args) },
}));

// CCS-205: a restore, import or download tells the user which live-config
// entries it removed and where the previous files were backed up.
const t = ((key: string, opts?: Record<string, unknown>) =>
  opts ? `${key} ${String(opts.ids ?? opts.paths)}` : key) as TFunction;

describe("live cleanup report", () => {
  beforeEach(() => toastInfo.mockReset());

  it("lists removed MCP servers, providers and backups", () => {
    expect(
      describeLiveCleanup(t, {
        mcpServers: ["fetch", "git"],
        providers: { opencode: ["a"], hermes: ["b"] },
        backups: ["/home/u/.cc-switch/backups/claude/claude_1.json"],
      }),
    ).toEqual([
      "settings.liveCleanup.mcpServers fetch, git",
      "settings.liveCleanup.providers opencode/a, hermes/b",
      "settings.liveCleanup.backups /home/u/.cc-switch/backups/claude/claude_1.json",
    ]);
  });

  it("shows one toast when something was removed", () => {
    notifyLiveCleanup(t, {
      mcpServers: [],
      providers: { openclaw: ["c"] },
      backups: [],
    });
    expect(toastInfo).toHaveBeenCalledTimes(1);
    expect(toastInfo.mock.calls[0][0]).toBe("settings.liveCleanup.title");
    expect(toastInfo.mock.calls[0][1]).toMatchObject({
      description: "settings.liveCleanup.providers openclaw/c",
    });
  });

  it("stays quiet when nothing was removed", () => {
    notifyLiveCleanup(t, undefined);
    notifyLiveCleanup(t, { mcpServers: [], providers: {}, backups: [] });
    expect(toastInfo).not.toHaveBeenCalled();
  });

  // CCS-205 follow-up: backups without removals mean every removal failed,
  // which the caller reports as a warning; no "removed" toast.
  it("stays quiet when only backups were made", () => {
    notifyLiveCleanup(t, {
      mcpServers: [],
      providers: { opencode: [] },
      backups: ["/home/u/.cc-switch/backups/opencode/opencode_1.json"],
    });
    expect(toastInfo).not.toHaveBeenCalled();
  });
});
