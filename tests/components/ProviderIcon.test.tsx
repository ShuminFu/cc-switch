import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProviderIcon } from "@/components/ProviderIcon";

describe("ProviderIcon", () => {
  it("does not re-parse its inline SVG when it re-renders", () => {
    const { container, rerender } = render(
      <ProviderIcon icon="openai" name="OpenAI" className="a" />,
    );
    const svg = container.querySelector("svg");
    expect(svg).not.toBeNull();

    // A new className forces a re-render with the same icon.
    rerender(<ProviderIcon icon="openai" name="OpenAI" className="b" />);

    // A fresh { __html } object made React reset innerHTML on every commit,
    // replacing the <svg> node (costly with dozens of preset icons).
    expect(container.querySelector("svg")).toBe(svg);
  });
});
