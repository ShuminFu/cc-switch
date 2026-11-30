import axe from "axe-core";

/**
 * Runs axe-core (CCS-733) and returns the serious/critical violations,
 * formatted for readable assertion failures. `color-contrast` needs real
 * layout and computed styles, which jsdom lacks; contrast is checked on the
 * theme tokens instead (tests/components/ThemeContrast.test.ts).
 */
export async function seriousAxeViolations(
  root: Element = document.body,
): Promise<string[]> {
  const results = await axe.run(root, {
    resultTypes: ["violations"],
    rules: { "color-contrast": { enabled: false } },
  });
  return results.violations
    .filter((v) => v.impact === "serious" || v.impact === "critical")
    .map(
      (v) =>
        `${v.id} (${v.impact}): ${v.help}\n` +
        v.nodes
          .slice(0, 5)
          .map((n) => `    ${n.target.join(" ")} :: ${n.html.slice(0, 160)}`)
          .join("\n"),
    );
}
