import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { UniversalProvider } from "@/types";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
    footer,
  }: {
    isOpen: boolean;
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) =>
    isOpen ? (
      <div>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({ value }: { value: string }) => (
    <pre data-testid="json-preview">{value}</pre>
  ),
}));

vi.mock("@/components/ProviderIcon", () => ({
  ProviderIcon: () => null,
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: () => null,
}));

import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";

const editingProvider: UniversalProvider = {
  id: "u1",
  name: "Relay",
  providerType: "custom",
  apps: { claude: true, codex: false, gemini: false },
  baseUrl: "https://api.example.com",
  apiKey: "sk-test",
  models: {
    claude: { model: "claude-main", haikuModel: "claude-haiku" },
  },
};

describe("UniversalProviderFormModal", () => {
  it("drops a cleared model override instead of saving an empty string", () => {
    const onSave = vi.fn();
    const onClose = vi.fn();

    render(
      <UniversalProviderFormModal
        isOpen
        onClose={onClose}
        onSave={onSave}
        editingProvider={editingProvider}
      />,
    );

    fireEvent.change(screen.getByDisplayValue("claude-haiku"), {
      target: { value: "" },
    });

    const claudePreview = JSON.parse(
      screen.getByTestId("json-preview").textContent ?? "{}",
    );
    expect(claudePreview.env.ANTHROPIC_DEFAULT_HAIKU_MODEL).toBe("claude-main");

    fireEvent.click(screen.getByRole("button", { name: "添加" }));

    expect(onSave).toHaveBeenCalledTimes(1);
    const saved = onSave.mock.calls[0][0] as UniversalProvider;
    expect(saved.id).toBe("u1");
    expect(saved.models.claude).toEqual({ model: "claude-main" });
    expect(saved.models.claude).not.toHaveProperty("haikuModel");
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
