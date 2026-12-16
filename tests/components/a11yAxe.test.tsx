import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AppToggleGroup } from "@/components/common/AppToggleGroup";
import PromptListItem from "@/components/prompts/PromptListItem";
import { SessionMessageItem } from "@/components/sessions/SessionMessageItem";
import { TooltipProvider } from "@/components/ui/tooltip";
import { axeViolations } from "../a11y/axe";

/** CCS-091: axe-core finds no violations in these components. */
describe("axe checks (CCS-091)", () => {
  it("AppToggleGroup", async () => {
    const { container } = render(
      <TooltipProvider>
        <AppToggleGroup
          apps={{ claude: true, codex: false }}
          appIds={["claude", "codex", "gemini"]}
          onToggle={vi.fn()}
        />
      </TooltipProvider>,
    );
    expect(await axeViolations(container)).toEqual([]);
  });

  it("PromptListItem", async () => {
    const { container } = render(
      <PromptListItem
        id="p1"
        prompt={{
          id: "p1",
          name: "Reviewer",
          content: "Review code",
          description: "Code review prompt",
          enabled: true,
        }}
        onToggle={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onCopyToApps={vi.fn()}
      />,
    );
    expect(await axeViolations(container)).toEqual([]);
    expect(screen.getByRole("switch", { name: "Reviewer" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Edit" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Delete" })).toBeTruthy();
  });

  it("names the session message copy button (F4-17)", async () => {
    const { container } = render(
      <TooltipProvider>
        <SessionMessageItem
          message={{ role: "user", content: "hello" }}
          isActive={false}
          onCopy={vi.fn()}
        />
      </TooltipProvider>,
    );
    const copy = screen.getByRole("button", { name: "Copy Message" });
    // Visible when it has keyboard focus, not only on hover.
    expect(copy.className).toContain("focus-visible:opacity-100");
    expect(await axeViolations(container)).toEqual([]);
  });
});
