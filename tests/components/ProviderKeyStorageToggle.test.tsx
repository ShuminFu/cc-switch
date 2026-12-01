import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getProviderKeyStorage: vi.fn(),
  setProviderKeyStorage: vi.fn(),
}));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return { ...actual, settingsApi: { ...actual.settingsApi, ...api } };
});
vi.mock("sonner", () => ({ toast: toastMock }));

import { ProviderKeyStorageToggle } from "@/components/settings/ProviderKeyStorageToggle";

function renderToggle() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <ProviderKeyStorageToggle />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("ProviderKeyStorageToggle (CCS-304)", () => {
  it("migrates keys and shows the report with unresolved references", async () => {
    api.getProviderKeyStorage.mockResolvedValue({
      enabled: false,
      keychainAvailable: true,
      keysInKeychain: 0,
    });
    api.setProviderKeyStorage.mockResolvedValue({
      providers: 3,
      keys: 4,
      unresolved: 1,
    });
    renderToggle();
    const toggle = await screen.findByRole("switch");
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(toggle).not.toBeDisabled();
    expect(
      screen.getByText("settings.providerKeyStorage.tomlNote"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("settings.providerKeyStorage.exportNote"),
    ).toBeInTheDocument();

    fireEvent.click(toggle);
    await waitFor(() =>
      expect(api.setProviderKeyStorage).toHaveBeenCalledWith(true),
    );
    const report = await screen.findByTestId("provider-key-migration");
    expect(report).toHaveTextContent("settings.providerKeyStorage.reportIn");
    expect(report).toHaveTextContent("settings.providerKeyStorage.unresolved");
    await waitFor(() => expect(toastMock.success).toHaveBeenCalled());
  });

  it("is disabled with an explanation without a keychain", async () => {
    api.getProviderKeyStorage.mockResolvedValue({
      enabled: false,
      keychainAvailable: false,
      keysInKeychain: 0,
    });
    renderToggle();
    expect(await screen.findByRole("switch")).toBeDisabled();
    expect(
      screen.getByText("settings.providerKeyStorage.unavailable"),
    ).toBeInTheDocument();
  });

  it("reports a failed migration", async () => {
    api.getProviderKeyStorage.mockResolvedValue({
      enabled: true,
      keychainAvailable: true,
      keysInKeychain: 2,
    });
    api.setProviderKeyStorage.mockRejectedValue("[x.y] boom");
    renderToggle();
    expect(
      await screen.findByText("settings.providerKeyStorage.keysInKeychain"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("switch"));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.providerKeyStorage.failed",
      ),
    );
    expect(api.setProviderKeyStorage).toHaveBeenCalledWith(false);
  });
});
