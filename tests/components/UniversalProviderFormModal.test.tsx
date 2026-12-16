import { act, fireEvent, render } from "@testing-library/react";
import i18n from "i18next";
import { afterEach, describe, expect, it, vi } from "vitest";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";
import type { UniversalProvider } from "@/types";

vi.mock("@/components/JsonEditor", () => ({
  default: ({ value }: { value: string }) => (
    <pre data-testid="json-preview">{value}</pre>
  ),
}));

const KEY = "sk-relay-0123456789abcdefWXYZ";

const provider: UniversalProvider = {
  id: "u1",
  name: "Shared Relay",
  providerType: "custom",
  apps: { claude: true, codex: true, gemini: true },
  baseUrl: "https://relay.example.com",
  apiKey: KEY,
  models: {},
};

describe("UniversalProviderFormModal (CCS-051)", () => {
  it("shows only a key fingerprint in the config previews", () => {
    const { getAllByTestId } = render(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={provider}
      />,
    );
    const previews = getAllByTestId("json-preview");
    expect(previews).toHaveLength(3);
    for (const preview of previews) {
      expect(preview.textContent).not.toContain(KEY);
      expect(preview.textContent).toContain("…WXYZ");
    }
  });
});

describe("UniversalProviderFormModal language switch (review B24)", () => {
  afterEach(async () => {
    await act(async () => {
      await i18n.changeLanguage("en");
    });
  });

  const typeInto = (id: string, value: string) => {
    // FullScreenPanel renders through a portal, so query the document.
    const input = document.querySelector<HTMLInputElement>(`#${id}`);
    expect(input).not.toBeNull();
    fireEvent.change(input!, { target: { value } });
    return input!;
  };

  it.each([
    ["create", null],
    ["edit", provider],
  ])(
    "keeps typed values when the language changes (%s mode)",
    async (_mode, editingProvider) => {
      render(
        <UniversalProviderFormModal
          isOpen
          onClose={vi.fn()}
          onSave={vi.fn()}
          editingProvider={editingProvider}
        />,
      );
      const name = typeInto("name", "My typed name");
      const baseUrl = typeInto("baseUrl", "https://typed.example");

      await act(async () => {
        await i18n.changeLanguage("zh");
      });

      expect(name.value).toBe("My typed name");
      expect(baseUrl.value).toBe("https://typed.example");
    },
  );
});
