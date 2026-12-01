import { render, screen } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { KeychainSecretsField } from "@/components/settings/KeychainSecretsField";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key} ${JSON.stringify(opts)}` : key,
  }),
}));

const { apiMock } = vi.hoisted(() => ({
  apiMock: {
    getSecretStorageStatus: vi.fn(),
    migrateSecretsToKeychain: vi.fn(),
    restoreSecretsFromKeychain: vi.fn(),
    scrubBackupSecrets: vi.fn(),
  },
}));

vi.mock("@/lib/api/settings", () => ({ settingsApi: apiMock }));

const base = {
  enabled: true,
  keychainSecrets: 3,
  databaseSecrets: 0,
  backend: "keychain",
  fileSecrets: 0,
  filePath: null,
  fileError: null,
};

function renderField() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <KeychainSecretsField />
    </QueryClientProvider>,
  );
}

describe("KeychainSecretsField backend (FEAT-12)", () => {
  beforeEach(() => {
    apiMock.getSecretStorageStatus.mockReset();
  });

  it("shows the system keychain as the active backend", async () => {
    apiMock.getSecretStorageStatus.mockResolvedValue(base);
    renderField();
    expect(
      await screen.findByTestId("secret-storage-backend"),
    ).toHaveTextContent("settings.keychainSecrets.backendKeychain");
    expect(
      screen.queryByText(/settings.keychainSecrets.fileEntries/),
    ).not.toBeInTheDocument();
  });

  it("explains the encrypted-file fallback and where it lives", async () => {
    apiMock.getSecretStorageStatus.mockResolvedValue({
      ...base,
      backend: "encryptedFile",
      fileSecrets: 3,
      filePath: "/home/u/.cc-switch/secret-vault.bin",
    });
    renderField();
    expect(
      await screen.findByTestId("secret-storage-backend"),
    ).toHaveTextContent("settings.keychainSecrets.backendFile");
    expect(
      screen.getByText(/settings.keychainSecrets.fileEntries/),
    ).toHaveTextContent('"count":3');
    expect(
      screen.getByText("/home/u/.cc-switch/secret-vault.bin"),
    ).toBeInTheDocument();
  });

  it("reports an unreadable encrypted file even with the mode off", async () => {
    apiMock.getSecretStorageStatus.mockResolvedValue({
      ...base,
      enabled: false,
      backend: null,
      fileError: "corrupted",
    });
    renderField();
    expect(
      await screen.findByText(/settings.keychainSecrets.fileError/),
    ).toHaveTextContent("corrupted");
    expect(
      screen.queryByTestId("secret-storage-backend"),
    ).not.toBeInTheDocument();
  });
});
