import { render, screen } from "@testing-library/react";
import { describe, it, expect } from "vitest";
import "@testing-library/jest-dom";
import { IconButton } from "@/components/ui/icon-button";

describe("A11Y-01 IconButton", () => {
  it("exposes its label as the accessible name and tooltip", () => {
    render(
      <IconButton label="Delete provider">
        <svg />
      </IconButton>,
    );
    const button = screen.getByRole("button", { name: "Delete provider" });
    expect(button).toHaveAttribute("title", "Delete provider");
    expect(button).toHaveAttribute("type", "button");
  });

  it("keeps an explicit title", () => {
    render(
      <IconButton label="Next page" title="Go to the next page">
        <svg />
      </IconButton>,
    );
    expect(screen.getByRole("button", { name: "Next page" })).toHaveAttribute(
      "title",
      "Go to the next page",
    );
  });
});
