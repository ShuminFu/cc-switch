/** Universal provider form: required fields, add and save-and-sync (CCS-1406). */
import { fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";
import type { UniversalProvider } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

const wrap = (ui: React.ReactElement) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      {ui}
    </QueryClientProvider>,
  );

const fill = () => {
  fireEvent.change(document.getElementById("name")!, {
    target: { value: "Relay" },
  });
  fireEvent.change(document.getElementById("baseUrl")!, {
    target: { value: "https://relay.example.com" },
  });
  fireEvent.change(document.getElementById("apiKey")!, {
    target: { value: "sk-1" },
  });
};

describe("UniversalProviderFormModal", () => {
  it("adds a provider once name, URL and key are filled", () => {
    const onSave = vi.fn();
    wrap(
      <UniversalProviderFormModal isOpen onClose={vi.fn()} onSave={onSave} />,
    );
    const add = screen.getByRole("button", { name: "common.add" });
    expect(add).toBeDisabled();
    fill();
    expect(add).not.toBeDisabled();
    fireEvent.click(add);
    expect(onSave).toHaveBeenCalledTimes(1);
    const saved = onSave.mock.calls[0][0] as UniversalProvider;
    expect(saved.name).toBe("Relay");
    expect(saved.baseUrl).toBe("https://relay.example.com");
    expect(saved.apiKey).toBe("sk-1");
  });

  it("confirms save-and-sync for an edited provider", () => {
    const onSaveAndSync = vi.fn();
    const editing = {
      id: "u1",
      name: "Relay",
      providerType: "newapi",
      apps: { claude: true, codex: true, gemini: true },
      baseUrl: "https://relay.example.com",
      apiKey: "sk-1",
      models: {},
    } as unknown as UniversalProvider;
    wrap(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        onSaveAndSync={onSaveAndSync}
        editingProvider={editing}
      />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: /universalProvider.saveAndSync/ }),
    );
    const dialogs = screen.getAllByRole("dialog");
    const confirm = within(dialogs.at(-1)!).getAllByRole("button", {
      name: /universalProvider.saveAndSync/,
    });
    fireEvent.click(confirm.at(-1)!);
    expect(onSaveAndSync).toHaveBeenCalledWith(
      expect.objectContaining({ id: "u1", name: "Relay" }),
    );
  });
});
