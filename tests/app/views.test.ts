import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import {
  backTarget,
  showsOpenClawHealth,
  viewTitle,
  type View,
} from "@/app/views";

const t = ((key: string, options?: Record<string, unknown>) =>
  options ? `${key}${JSON.stringify(options)}` : key) as unknown as TFunction;

const ALL_VIEWS: View[] = [
  "providers",
  "settings",
  "prompts",
  "skills",
  "skillsDiscovery",
  "mcp",
  "agents",
  "universal",
  "sessions",
  "workspace",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
  "hermesMemory",
];

describe("app views (REF-20)", () => {
  it("every sub-view has a title; providers shows the brand header instead", () => {
    for (const view of ALL_VIEWS) {
      const title = viewTitle(view, t, "claude");
      if (view === "providers") expect(title).toBeNull();
      else expect(title, view).toBeTruthy();
    }
    expect(viewTitle("prompts", t, "codex")).toBe(
      'prompts.title{"appName":"apps.codex"}',
    );
    expect(viewTitle("skillsDiscovery", t, "claude")).toBe("skills.title");
  });

  it("back goes to skills from discovery and to providers otherwise", () => {
    expect(backTarget("skillsDiscovery")).toBe("skills");
    expect(backTarget("mcp")).toBe("providers");
    expect(backTarget("openclawEnv")).toBe("providers");
  });

  it("OpenClaw health warnings show on its own pages only", () => {
    expect(showsOpenClawHealth("openclawTools")).toBe(true);
    expect(showsOpenClawHealth("providers")).toBe(true);
    expect(showsOpenClawHealth("settings")).toBe(false);
    expect(showsOpenClawHealth("hermesMemory")).toBe(false);
  });
});
