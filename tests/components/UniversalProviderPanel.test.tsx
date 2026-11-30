import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { UniversalProvider } from "@/types";

const { api, toast } = vi.hoisted(() => ({
  api: {
    getAll: vi.fn(),
    upsert: vi.fn(),
    sync: vi.fn(),
    delete: vi.fn(),
  },
  toast: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("@/lib/api", () => ({ universalProvidersApi: api }));
vi.mock("sonner", () => ({ toast }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("@/components/universal/UniversalProviderCard", () => ({
  UniversalProviderCard: ({
    provider,
    onEdit,
    onDelete,
    onDuplicate,
  }: {
    provider: UniversalProvider;
    onEdit: (p: UniversalProvider) => void;
    onDelete: (id: string) => void;
    onDuplicate: (p: UniversalProvider) => void;
  }) => (
    <div>
      <span>card-{provider.name}</span>
      <button onClick={() => onEdit(provider)}>edit-{provider.id}</button>
      <button onClick={() => onDelete(provider.id)}>
        delete-{provider.id}
      </button>
      <button onClick={() => onDuplicate(provider)}>dup-{provider.id}</button>
    </div>
  ),
}));
vi.mock("@/components/universal/UniversalProviderFormModal", () => ({
  UniversalProviderFormModal: ({
    isOpen,
    editingProvider,
    onSave,
  }: {
    isOpen: boolean;
    editingProvider: UniversalProvider | null;
    onSave: (p: UniversalProvider) => void;
  }) =>
    isOpen ? (
      <button
        onClick={() =>
          onSave(
            editingProvider ??
              ({ id: "new", name: "New" } as UniversalProvider),
          )
        }
      >
        form-save
      </button>
    ) : null,
}));

import { UniversalProviderPanel } from "@/components/universal/UniversalProviderPanel";

const acme = { id: "u1", name: "Acme" } as UniversalProvider;

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <UniversalProviderPanel />
    </QueryClientProvider>,
  );
}

describe("UniversalProviderPanel (REF-03)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.getAll.mockResolvedValue({ u1: acme });
    api.upsert.mockResolvedValue(undefined);
    api.sync.mockResolvedValue(undefined);
    api.delete.mockResolvedValue(undefined);
  });

  it("lists providers from the query", async () => {
    renderPanel();
    expect(await screen.findByText("card-Acme")).toBeInTheDocument();
  });

  it("toasts when loading fails", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    api.getAll.mockRejectedValue(new Error("db"));
    renderPanel();
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("universalProvider.loadError"),
    );
  });

  it("editing saves without syncing and refetches the list", async () => {
    renderPanel();
    fireEvent.click(await screen.findByText("edit-u1"));
    fireEvent.click(screen.getByText("form-save"));
    await waitFor(() => expect(api.upsert).toHaveBeenCalledWith(acme));
    expect(api.sync).not.toHaveBeenCalled();
    await waitFor(() => expect(api.getAll).toHaveBeenCalledTimes(2));
  });

  it("duplicating saves a renamed copy and syncs it", async () => {
    renderPanel();
    fireEvent.click(await screen.findByText("dup-u1"));
    await waitFor(() => expect(api.sync).toHaveBeenCalledTimes(1));
    const copy = api.upsert.mock.calls[0][0] as UniversalProvider;
    expect(copy.name).toBe("Acme copy");
    expect(copy.id).not.toBe("u1");
    expect(api.sync).toHaveBeenCalledWith(copy.id);
  });

  it("delete offers an undo that restores and re-syncs the provider", async () => {
    renderPanel();
    fireEvent.click(await screen.findByText("delete-u1"));
    fireEvent.click(await screen.findByText("common.delete"));
    await waitFor(() => expect(api.delete).toHaveBeenCalledWith("u1"));
    const [, opts] = toast.success.mock.calls.find(
      ([msg]) => msg === "universalProvider.deleted",
    )!;
    opts.action.onClick();
    await waitFor(() => expect(api.sync).toHaveBeenCalledWith("u1"));
    expect(api.upsert).toHaveBeenCalledWith(acme);
  });
});
