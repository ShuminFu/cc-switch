import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, o?: { name?: string }) =>
      o?.name ? `${key}:${o.name}` : key,
  }),
}));
vi.mock("@/components/providers/AddProviderDialog", () => ({
  AddProviderDialog: () => null,
}));
vi.mock("@/components/providers/EditProviderDialog", () => ({
  EditProviderDialog: ({
    open,
    provider,
    onSubmit,
  }: {
    open: boolean;
    provider: Provider | null;
    onSubmit: (v: { provider: Provider; originalId?: string }) => void;
  }) =>
    open && provider ? (
      <button onClick={() => onSubmit({ provider, originalId: "old" })}>
        save-{provider.id}
      </button>
    ) : null,
}));
vi.mock("@/components/UsageScriptModal", () => ({ default: () => null }));

import { ProviderDialogs } from "@/app/ProviderDialogs";

const p = { id: "p1", name: "Acme", settingsConfig: {} } as Provider;

const base = {
  appId: "claude" as const,
  isProxyTakeover: false,
  addOpen: false,
  onAddOpenChange: vi.fn(),
  addProvider: vi.fn() as any,
  editingProvider: null,
  onEditClose: vi.fn(),
  updateProvider: vi.fn() as any,
  usageProvider: null,
  onUsageClose: vi.fn(),
  saveUsageScript: vi.fn() as any,
  confirmAction: null,
  onConfirm: vi.fn(),
  onConfirmCancel: vi.fn(),
};

describe("ProviderDialogs (REF-20)", () => {
  it("saves an edit with the original id, then closes", async () => {
    const updateProvider = vi.fn().mockResolvedValue(undefined);
    const onEditClose = vi.fn();
    render(
      <ProviderDialogs
        {...base}
        editingProvider={p}
        updateProvider={updateProvider}
        onEditClose={onEditClose}
      />,
    );
    fireEvent.click(screen.getByText("save-p1"));
    await vi.waitFor(() => expect(onEditClose).toHaveBeenCalled());
    expect(updateProvider).toHaveBeenCalledWith(p, "old");
  });

  it("words the confirm dialog for remove vs delete", () => {
    const { rerender } = render(
      <ProviderDialogs
        {...base}
        confirmAction={{ provider: p, action: "remove" }}
      />,
    );
    expect(screen.getByText("confirm.removeProvider")).toBeInTheDocument();
    expect(
      screen.getByText("confirm.removeProviderMessage:Acme"),
    ).toBeInTheDocument();
    rerender(
      <ProviderDialogs
        {...base}
        confirmAction={{ provider: p, action: "delete" }}
      />,
    );
    expect(screen.getByText("confirm.deleteProvider")).toBeInTheDocument();
    expect(
      screen.getByText("confirm.deleteProviderMessage:Acme"),
    ).toBeInTheDocument();
  });
});
