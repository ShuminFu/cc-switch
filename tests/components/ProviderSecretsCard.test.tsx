import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ProviderSecretsCard } from "@/components/settings/ProviderSecretsCard";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
const { toastSuccess } = vi.hoisted(() => ({ toastSuccess: vi.fn() }));
vi.mock("sonner", () => ({ toast: { success: toastSuccess, error: vi.fn() } }));
vi.mock("@/components/ui/switch", () => ({
  Switch: ({ checked, onCheckedChange, disabled, ...props }: any) => (
    <button
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onCheckedChange?.(!checked)}
      {...props}
    />
  ),
}));
const { api } = vi.hoisted(() => ({
  api: {
    getProviderSecretsVaultStatus: vi.fn(),
    setProviderSecretsInKeychain: vi.fn(),
    getSecretVaultStatus: vi.fn(),
  },
}));
vi.mock("@/lib/api/settings", () => ({ settingsApi: api }));

function renderIt() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ProviderSecretsCard />
    </QueryClientProvider>,
  );
}

describe("ProviderSecretsCard", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.getSecretVaultStatus.mockResolvedValue({
      mode: "keychain",
      references: 0,
      unresolvedReferences: 0,
    });
    toastSuccess.mockReset();
  });

  it("shows the active vault and turns it off", async () => {
    api.getProviderSecretsVaultStatus
      .mockResolvedValueOnce({ enabled: true, active: true })
      .mockResolvedValue({ enabled: false, active: false });
    api.setProviderSecretsInKeychain.mockResolvedValue(3);
    renderIt();
    expect(
      await screen.findByText("settings.providerSecrets.statusActive"),
    ).toBeInTheDocument();
    const toggle = screen.getByRole("switch");
    await waitFor(() => expect(toggle).not.toBeDisabled());
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(api.setProviderSecretsInKeychain).toHaveBeenCalledWith(false),
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "settings.providerSecrets.disabledToast",
    );
    expect(
      await screen.findByText("settings.providerSecrets.statusOff"),
    ).toBeInTheDocument();
  });

  it("explains when no credential store is available", async () => {
    api.getProviderSecretsVaultStatus.mockResolvedValue({
      enabled: true,
      active: false,
    });
    renderIt();
    expect(
      await screen.findByText("settings.providerSecrets.statusUnavailable"),
    ).toBeInTheDocument();
  });
});
