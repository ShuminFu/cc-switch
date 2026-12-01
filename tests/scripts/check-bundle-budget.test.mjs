// CCS-1104: modules moved out of the startup bundle must not return.
import { describe, expect, it } from "vitest";
import {
  FORBIDDEN_IN_INITIAL,
  forbiddenInitialModules,
  lazyViewChunks,
  lazyViewFailures,
  parseForbidArgs,
} from "../../scripts/check-bundle-budget.mjs";

describe("forbidden startup modules", () => {
  it("fails when a forbidden module or package is in an initial chunk", () => {
    const initial = [
      "src/App.tsx",
      "cmdk/dist/index.mjs",
      "src/components/DeepLinkImportHost.tsx",
      "src/components/DeepLinkImportDialog.tsx",
      "framer-motion/dist/es/gestures/drag/VisualElementDragControls.mjs",
    ];
    expect(forbiddenInitialModules(initial, FORBIDDEN_IN_INITIAL)).toEqual([
      { pattern: "cmdk/", id: "cmdk/dist/index.mjs" },
      {
        pattern: "src/components/DeepLinkImportDialog.tsx",
        id: "src/components/DeepLinkImportDialog.tsx",
      },
      {
        pattern: "framer-motion/dist/es/gestures/drag/",
        id: "framer-motion/dist/es/gestures/drag/VisualElementDragControls.mjs",
      },
    ]);
  });

  it("keeps the framer-motion animation features out of startup (CCS-1102)", () => {
    const initial = [
      "framer-motion/dist/es/components/LazyMotion/index.mjs",
      "framer-motion/dist/es/render/VisualElement.mjs",
      "framer-motion/dist/es/render/utils/animation-state.mjs",
      "src/lib/theme/motionFeatures.ts",
    ];
    expect(
      forbiddenInitialModules(initial, FORBIDDEN_IN_INITIAL)
        .map((h) => h.id)
        .sort(),
    ).toEqual(initial.slice(1).sort());
  });

  it("passes a startup bundle without them", () => {
    expect(
      forbiddenInitialModules(
        ["src/App.tsx", "src/config/hermesProviderMarkers.ts"],
        FORBIDDEN_IN_INITIAL,
      ),
    ).toEqual([]);
  });

  it("adds --forbid ids from the command line", () => {
    expect(
      parseForbidArgs(["--forbid", "recharts/", "--forbid=src/x.ts", "-v"]),
    ).toEqual(["recharts/", "src/x.ts"]);
    expect(
      forbiddenInitialModules(
        ["recharts/es6/index.js"],
        parseForbidArgs(["--forbid", "recharts/"]),
      ),
    ).toHaveLength(1);
  });
});

describe("lazy view budgets and isolation (CCS-1105)", () => {
  const chunk = (
    file,
    modules,
    imports = [],
    bytes = 1000,
    initial = false,
  ) => ({
    file,
    bytes,
    initial,
    facade: modules[0],
    imports,
    modules,
  });
  const report = {
    chunks: [
      chunk("index.js", ["src/main.tsx"], [], 500_000, true),
      chunk(
        "ProviderForm.js",
        ["src/components/providers/forms/ProviderForm.tsx"],
        ["index.js", "shared.js"],
      ),
      chunk(
        "ClaudeSection.js",
        ["src/components/providers/forms/sections/ClaudeSection.tsx"],
        ["shared.js"],
      ),
      chunk("shared.js", ["src/components/ui/select.tsx"]),
      chunk("OpenCodeSection.js", [
        "src/components/providers/forms/sections/OpenCodeSection.tsx",
        "src/components/providers/forms/OmoFormFields.tsx",
      ]),
      chunk(
        "SettingsPage.js",
        ["src/components/settings/SettingsPage.tsx"],
        ["shared.js"],
        150_000,
      ),
    ],
  };

  it("counts a view's own chunks and their static imports, not startup ones", () => {
    expect(
      lazyViewChunks(report, ["src/components/settings/SettingsPage.tsx"]).map(
        (c) => c.file,
      ),
    ).toEqual(["SettingsPage.js", "shared.js"]);
  });

  it("passes when the Claude form and the general tab stay within limits", () => {
    expect(lazyViewFailures(report)).toEqual([]);
  });

  it("fails when the Claude form pulls the OpenCode / OMO chunk", () => {
    const coupled = structuredClone(report);
    coupled.chunks[2].imports.push("OpenCodeSection.js");
    expect(lazyViewFailures(coupled)).toEqual([
      "Claude provider form fetches src/components/providers/forms/OmoFormFields.tsx",
      "Claude provider form fetches src/components/providers/forms/sections/OpenCodeSection.tsx",
    ]);
  });

  it("fails when the general tab's chunks exceed 200 KB", () => {
    const heavy = structuredClone(report);
    heavy.chunks[5].bytes = 250 * 1024;
    expect(lazyViewFailures(heavy)).toEqual([
      expect.stringMatching(/^Settings → General: 251 KB > 200 KB$/),
    ]);
  });
});
