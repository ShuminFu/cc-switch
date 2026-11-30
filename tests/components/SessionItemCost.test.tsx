import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionItem } from "@/components/sessions/SessionItem";

const session = {
  providerId: "claude",
  sessionId: "abc",
  title: "Fix the parser",
  sourcePath: "/s/abc.jsonl",
  lastActiveAt: Date.now(),
};

function renderItem(cost?: Parameters<typeof SessionItem>[0]["cost"]) {
  return render(
    <TooltipProvider>
      <SessionItem
        session={session}
        isSelected={false}
        selectionMode={false}
        isChecked={false}
        onSelect={() => undefined}
        onToggleChecked={() => undefined}
        cost={cost}
      />
    </TooltipProvider>,
  );
}

describe("UX-13: cost per session in the list", () => {
  it("shows the linked cost with request and match details", () => {
    renderItem({
      providerId: "claude",
      sessionId: "abc",
      sourcePath: "/s/abc.jsonl",
      requests: 3,
      inputTokens: 1200,
      outputTokens: 300,
      totalCostUsd: "0.4567",
      matchedBy: "sessionId",
    });
    const badge = screen.getByTestId("session-cost");
    expect(badge).toHaveTextContent("$0.46");
    expect(badge.getAttribute("title")).toBe("sessionManager.cost.tooltip");
  });

  it("shows tiny amounts with more precision", () => {
    renderItem({
      providerId: "claude",
      sessionId: "abc",
      sourcePath: "/s/abc.jsonl",
      requests: 1,
      inputTokens: 10,
      outputTokens: 5,
      totalCostUsd: "0.00042",
      matchedBy: "workingDirectory",
    });
    expect(screen.getByTestId("session-cost")).toHaveTextContent("$0.0004");
  });

  it("shows nothing for sessions without linked usage", () => {
    renderItem();
    expect(screen.queryByTestId("session-cost")).toBeNull();
  });
});
