// Drains the per-test hygiene queues filled by tests/setupTests.ts and returns
// one message listing every problem, or null. Both queues are always emptied,
// so a test that triggers several problems cannot leak the rest into the next
// test in the file (review B01).
export function drainHygieneProblems(
  unknownDomProps: string[],
  unhandledInvokes: string[],
): string | null {
  const unknownProps = unknownDomProps.splice(0);
  const unhandled = unhandledInvokes.splice(0);
  const problems: string[] = [];
  if (unknownProps.length > 0) {
    problems.push(
      `Unknown DOM prop(s) forwarded to an element: ${[...new Set(unknownProps)].join(", ")}. ` +
        "Destructure them out before spreading props onto a DOM element.",
    );
  }
  if (unhandled.length > 0) {
    problems.push(
      `Unmocked Tauri invoke(s): ${[...new Set(unhandled)].join(", ")}. ` +
        "Add a handler in tests/msw/handlers.ts or mock it in the test.",
    );
  }
  return problems.length > 0 ? problems.join("\n") : null;
}
