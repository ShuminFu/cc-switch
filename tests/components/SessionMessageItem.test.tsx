import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SessionMessageItem } from "@/components/sessions/SessionMessageItem";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { SessionMessage } from "@/types";

function renderMessage(message: SessionMessage) {
  return render(
    <TooltipProvider>
      <SessionMessageItem message={message} isActive={false} onCopy={vi.fn()} />
    </TooltipProvider>,
  );
}

describe("SessionMessageItem", () => {
  it("says so when the backend cut the message short", () => {
    renderMessage({ role: "tool", content: "first part…", truncated: true });

    expect(
      screen.getByText("sessionManager.contentTruncated"),
    ).toBeInTheDocument();
  });

  it("adds no note to a complete message", () => {
    renderMessage({ role: "tool", content: "all of it" });

    expect(
      screen.queryByText("sessionManager.contentTruncated"),
    ).not.toBeInTheDocument();
  });
});
