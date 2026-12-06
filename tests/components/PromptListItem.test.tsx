import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import PromptListItem from "@/components/prompts/PromptListItem";
import type { Prompt } from "@/lib/api";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      key === "prompts.toggleAria" ? `Enable ${String(options?.name)}` : key,
  }),
}));

const makePrompt = (overrides: Partial<Prompt> = {}): Prompt => ({
  id: "prompt-1",
  name: "Project Rules",
  content: "Be concise",
  enabled: false,
  ...overrides,
});

describe("PromptListItem", () => {
  it("switch is named after the prompt", () => {
    const onToggle = vi.fn();
    render(
      <PromptListItem
        id="prompt-1"
        prompt={makePrompt()}
        onToggle={onToggle}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
      />,
    );

    const toggle = screen.getByRole("switch", { name: "Enable Project Rules" });
    expect(toggle).toHaveAttribute("aria-checked", "false");

    fireEvent.click(toggle);
    expect(onToggle).toHaveBeenCalledWith("prompt-1", true);
  });
});
