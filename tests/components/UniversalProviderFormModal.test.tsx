import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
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
