import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { unknownDomPropName } from "../unknownDomProps";
import { drainHygieneProblems } from "../hygieneQueues";

// CCS-028: the global setup (tests/setupTests.ts) turns React's
// unknown-DOM-prop warning into a test failure via unknownDomPropName.
describe("unknownDomPropName", () => {
  it("names the prop React warns about when it reaches a DOM element", () => {
    const Leaky = (props: Record<string, unknown>) => <div {...props} />;
    const calls: unknown[][] = [];
    const wrapped = console.error;
    console.error = (...args: unknown[]) => {
      calls.push(args);
    };
    try {
      render(<Leaky showValidation />);
    } finally {
      console.error = wrapped;
    }
    expect(calls.map(unknownDomPropName)).toContain("showValidation");
  });

  it("parses an already formatted message and ignores other errors", () => {
    expect(
      unknownDomPropName([
        "Warning: React does not recognize the `darkMode` prop on a DOM element.",
      ]),
    ).toBe("darkMode");
    expect(unknownDomPropName(["Warning: something else"])).toBeNull();
    expect(unknownDomPropName([new Error("x")])).toBeNull();
  });
});

describe("drainHygieneProblems", () => {
  it("drains both queues and reports every problem at once", () => {
    const props = ["showValidation", "showValidation"];
    const invokes = ["get_settings"];
    const message = drainHygieneProblems(props, invokes);
    expect(message).toContain(
      "Unknown DOM prop(s) forwarded to an element: showValidation.",
    );
    expect(message).toContain("Unmocked Tauri invoke(s): get_settings.");
    // Nothing is left behind to fail the next test in the file.
    expect(props).toEqual([]);
    expect(invokes).toEqual([]);
    expect(drainHygieneProblems(props, invokes)).toBeNull();
  });
});
