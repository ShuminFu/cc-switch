import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import PromptFormPanel from "@/components/prompts/PromptFormPanel";

const m = vi.hoisted(() => ({ renderPreview: vi.fn() }));

vi.mock("@/lib/api", () => ({
  promptsApi: { renderPreview: m.renderPreview },
}));
vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (v: string) => void;
  }) => (
    <textarea
      data-testid="editor"
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));
vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
}));

describe("PromptFormPanel template preview (PROMPT-F1)", () => {
  beforeEach(() => {
    m.renderPreview.mockReset();
  });

  it("lists the template variables and previews the rendered content", async () => {
    m.renderPreview.mockResolvedValue("# Acme\nUse tabs.");
    render(
      <PromptFormPanel appId="claude" onSave={vi.fn()} onClose={vi.fn()} />,
    );
    expect(screen.getByText(/\{\{include:Name\}\}/)).toBeInTheDocument();

    fireEvent.change(screen.getByTestId("editor"), {
      target: { value: "# {{project}}\n{{include:Style}}" },
    });
    fireEvent.click(screen.getByText("prompts.template.preview"));
    await waitFor(() =>
      expect(screen.getByTestId("prompt-preview")).toHaveTextContent(
        "# Acme Use tabs.",
      ),
    );
    expect(m.renderPreview).toHaveBeenCalledWith(
      "claude",
      "# {{project}}\n{{include:Style}}",
    );

    fireEvent.click(screen.getByText("prompts.template.hidePreview"));
    expect(screen.queryByTestId("prompt-preview")).not.toBeInTheDocument();
  });
});
