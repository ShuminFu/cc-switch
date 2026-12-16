import axe from "axe-core";

/**
 * Run axe-core on a rendered subtree and return its violations as readable
 * strings (CCS-091). jsdom has no layout or styles, so rules that need them
 * (colour contrast) and page-level landmark rules for a component fragment
 * are off.
 */
export async function axeViolations(node: Element): Promise<string[]> {
  const results = await axe.run(node, {
    rules: {
      "color-contrast": { enabled: false },
      region: { enabled: false },
      "landmark-one-main": { enabled: false },
      "page-has-heading-one": { enabled: false },
    },
  });
  return results.violations.map(
    (violation) =>
      `${violation.id}: ${violation.help} -> ${violation.nodes
        .map((node) => node.html)
        .join(" | ")}`,
  );
}
