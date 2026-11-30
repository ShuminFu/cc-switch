import { describe, expect, it, vi } from "vitest";
import { gateProviderListActions } from "@/app/ProvidersView";
import type { AppId } from "@/lib/api";

const actions = {
  onRemoveFromConfig: vi.fn(),
  onDisableOmo: vi.fn(),
  onDisableOmoSlim: vi.fn(),
  onOpenTerminal: vi.fn(),
  onSetDefaultModel: vi.fn(),
  onSwitch: vi.fn(),
};

const exposed = (app: AppId) =>
  Object.entries(gateProviderListActions(app, actions))
    .filter(([, v]) => v !== undefined)
    .map(([k]) => k)
    .sort();

describe("gateProviderListActions (REF-20)", () => {
  it("exposes only the actions each app supports", () => {
    expect(exposed("claude")).toEqual(["onOpenTerminal"]);
    expect(exposed("claude-desktop")).toEqual([]);
    expect(exposed("codex")).toEqual([]);
    expect(exposed("gemini")).toEqual([]);
    expect(exposed("grokbuild")).toEqual([]);
    expect(exposed("opencode")).toEqual([
      "onDisableOmo",
      "onDisableOmoSlim",
      "onRemoveFromConfig",
    ]);
    expect(exposed("openclaw")).toEqual([
      "onRemoveFromConfig",
      "onSetAsDefault",
    ]);
    expect(exposed("hermes")).toEqual(["onRemoveFromConfig", "onSetAsDefault"]);
  });

  it("maps set-as-default to the default-model action on OpenClaw and to switching on Hermes", () => {
    expect(gateProviderListActions("openclaw", actions).onSetAsDefault).toBe(
      actions.onSetDefaultModel,
    );
    expect(gateProviderListActions("hermes", actions).onSetAsDefault).toBe(
      actions.onSwitch,
    );
  });
});
