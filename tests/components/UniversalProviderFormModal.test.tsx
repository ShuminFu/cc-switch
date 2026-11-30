import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { UniversalProvider } from "@/types";

vi.mock("@/components/JsonEditor", () => ({
  default: ({ value }: { value: string }) => (
    <pre data-testid="json-preview">{value}</pre>
  ),
}));

import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";

const fill = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe("UniversalProviderFormModal (QA-07)", () => {
  it("adds a provider from a preset with the chosen apps", () => {
    const onSave = vi.fn();
    const onClose = vi.fn();
    render(
      <UniversalProviderFormModal isOpen onClose={onClose} onSave={onSave} />,
    );

    fireEvent.click(screen.getByRole("button", { name: /NewAPI/ }));
    const add = screen.getByRole("button", { name: "common.add" });
    expect(add).toBeDisabled();

    fill("universalProvider.baseUrl", " https://gw.example ");
    fill("universalProvider.apiKey", " sk-test ");
    fireEvent.click(screen.getByRole("switch", { name: "OpenAI Codex" }));
    expect(add).toBeEnabled();
    fireEvent.click(add);

    expect(onSave).toHaveBeenCalledTimes(1);
    const saved: UniversalProvider = onSave.mock.calls[0][0];
    expect(saved).toMatchObject({
      name: "NewAPI",
      baseUrl: "https://gw.example",
      apiKey: "sk-test",
      apps: { claude: true, codex: false, gemini: true },
    });
    expect(saved.id).toBeTruthy();
    expect(onClose).toHaveBeenCalled();
  });

  it("previews the generated per-app config when editing", () => {
    render(
      <UniversalProviderFormModal
        isOpen
        onClose={() => {}}
        onSave={() => {}}
        editingProvider={{
          id: "u0",
          name: "G",
          providerType: "newapi",
          apps: { claude: true, codex: true, gemini: true },
          baseUrl: "",
          apiKey: "",
          models: {},
        }}
      />,
    );
    fill("universalProvider.baseUrl", "https://gw.example");
    fill("universalProvider.apiKey", "sk-preview");
    const preview = screen
      .getAllByTestId("json-preview")
      .map((n) => n.textContent)
      .join("\n");
    expect(preview).toContain("ANTHROPIC_BASE_URL");
    expect(preview).toContain("https://gw.example/v1");
    expect(preview).toContain("sk-preview");
  });

  it("edits an existing provider and confirms save-and-sync", () => {
    const onSave = vi.fn();
    const onSaveAndSync = vi.fn();
    const editing: UniversalProvider = {
      id: "u1",
      name: "Gateway",
      providerType: "newapi",
      apps: { claude: true, codex: true, gemini: false },
      baseUrl: "https://old.example",
      apiKey: "sk-old",
      models: {},
    };
    render(
      <UniversalProviderFormModal
        isOpen
        onClose={() => {}}
        onSave={onSave}
        onSaveAndSync={onSaveAndSync}
        editingProvider={editing}
      />,
    );
    expect(screen.getByLabelText("universalProvider.name")).toHaveValue(
      "Gateway",
    );
    // presets are only offered when adding
    expect(screen.queryByText("universalProvider.selectPreset")).toBeNull();

    fill("universalProvider.baseUrl", "https://new.example");
    fireEvent.click(
      screen.getByRole("button", { name: /universalProvider.saveAndSync/ }),
    );
    expect(onSaveAndSync).not.toHaveBeenCalled();
    const buttons = screen.getAllByRole("button", {
      name: /universalProvider.saveAndSync/,
    });
    fireEvent.click(buttons[buttons.length - 1]);
    expect(onSaveAndSync).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "u1",
        baseUrl: "https://new.example",
        apps: { claude: true, codex: true, gemini: false },
      }),
    );
    expect(onSave).not.toHaveBeenCalled();
  });
});
