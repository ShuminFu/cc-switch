// CCS-1104: modules moved out of the startup bundle must not return.
import { describe, expect, it } from "vitest";
import {
  FORBIDDEN_IN_INITIAL,
  forbiddenInitialModules,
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
