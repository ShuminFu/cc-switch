import axe from "axe-core";
import { expect } from "vitest";

/**
 * UX-03: run axe-core on a rendered tree and fail on serious or critical
 * violations. `color-contrast` needs a real layout engine, so it is checked
 * manually (docs/dev/accessibility.md) instead of in jsdom.
 */
export async function expectNoSeriousA11yViolations(
  root: Element | Document = document.body,
) {
  const result = await axe.run(root as Element, {
    rules: {
      "color-contrast": { enabled: false },
      // Fragments rendered by tests are not full pages.
      region: { enabled: false },
      "page-has-heading-one": { enabled: false },
      "landmark-one-main": { enabled: false },
    },
    resultTypes: ["violations"],
  });
  const serious = result.violations
    .filter((v) => v.impact === "serious" || v.impact === "critical")
    .map((v) => ({
      id: v.id,
      impact: v.impact,
      nodes: v.nodes.map((n) => n.html.slice(0, 160)),
    }));
  expect(serious).toEqual([]);
}
