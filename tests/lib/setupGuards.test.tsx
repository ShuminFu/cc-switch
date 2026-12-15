import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { unknownDomPropName } from "../unknownDomProps";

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
