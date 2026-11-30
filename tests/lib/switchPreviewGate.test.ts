import { afterEach, describe, expect, it } from "vitest";
import {
  confirmSwitch,
  registerSwitchPreviewHost,
  shouldPreviewSwitch,
} from "@/lib/switchPreviewGate";

describe("switch preview gate (CCS-716)", () => {
  afterEach(() => localStorage.clear());

  it("follows the preview mode", () => {
    expect(shouldPreviewSwitch(undefined, "claude", "a")).toBe(false);
    expect(shouldPreviewSwitch("never", "claude", "a")).toBe(false);
    expect(shouldPreviewSwitch("always", "claude", "a")).toBe(true);
    expect(shouldPreviewSwitch("firstSwitch", "claude", "a")).toBe(true);
  });

  it("asks the host and remembers a confirmed first switch", async () => {
    const unregister = registerSwitchPreviewHost((request) =>
      request.resolve(true),
    );
    await expect(confirmSwitch("firstSwitch", "codex", "p", "P")).resolves.toBe(
      true,
    );
    expect(shouldPreviewSwitch("firstSwitch", "codex", "p")).toBe(false);
    unregister();
  });

  it("a cancelled preview blocks the switch; no host never blocks", async () => {
    const unregister = registerSwitchPreviewHost((request) =>
      request.resolve(false),
    );
    await expect(confirmSwitch("always", "claude", "x", "X")).resolves.toBe(
      false,
    );
    unregister();
    await expect(confirmSwitch("always", "claude", "x", "X")).resolves.toBe(
      true,
    );
  });
});
