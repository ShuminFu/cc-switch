import { act, renderHook, waitFor } from "@testing-library/react";
import i18n from "i18next";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useDirectorySettings } from "@/hooks/useDirectorySettings";
import { useImportExport } from "@/hooks/useImportExport";
import type { SettingsFormState } from "@/hooks/useSettingsForm";
import en from "@/i18n/locales/en.json";

const toastErrorMock = vi.hoisted(() => vi.fn());
const settingsApiMock = vi.hoisted(() => ({
  openFileDialog: vi.fn(),
  saveFileDialog: vi.fn(),
  exportConfigToFile: vi.fn(),
  importConfigFromFile: vi.fn(),
  syncCurrentProvidersLive: vi.fn(),
  getAppConfigDirOverride: vi.fn(),
  getConfigDir: vi.fn(),
  selectConfigDirectory: vi.fn(),
  setAppConfigDirOverride: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({ settingsApi: settingsApiMock }));

vi.mock("@tauri-apps/api/path", () => ({
  homeDir: async () => "/home/mock",
  join: async (...segments: string[]) => segments.join("/"),
}));

const sources = import.meta.glob("../../src/**/*.{ts,tsx}", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

describe("file and directory dialog toasts (CCS-187)", () => {
  beforeEach(async () => {
    toastErrorMock.mockReset();
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterEach(async () => {
    await i18n.changeLanguage("zh");
  });

  it("cancelling the export save dialog shows no toast", async () => {
    settingsApiMock.saveFileDialog.mockResolvedValue(null);
    const { result } = renderHook(() => useImportExport());

    await act(async () => {
      await result.current.exportConfig();
    });

    expect(settingsApiMock.exportConfigToFile).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("a file-dialog failure does not mention SQL backups", async () => {
    settingsApiMock.openFileDialog.mockRejectedValue(new Error("boom"));
    const { result } = renderHook(() => useImportExport());

    await act(async () => {
      await result.current.selectImportFile();
    });

    expect(toastErrorMock).toHaveBeenCalledWith(
      en.settings.openFileDialogFailed,
    );
  });

  it("a directory-picker failure shows a directory-specific message", async () => {
    settingsApiMock.getAppConfigDirOverride.mockResolvedValue(null);
    settingsApiMock.getConfigDir.mockResolvedValue("/remote/dir");
    settingsApiMock.selectConfigDirectory.mockRejectedValue(new Error("x"));
    const { result } = renderHook(() =>
      useDirectorySettings({
        settings: { language: "en" } as SettingsFormState,
        onUpdateSettings: vi.fn(),
      }),
    );
    await waitFor(() => expect(result.current.isLoading).toBe(false));

    await act(async () => {
      await result.current.browseDirectory("codex");
    });

    expect(toastErrorMock).toHaveBeenCalledWith(
      en.settings.selectDirectoryFailed,
    );
    expect(en.settings.selectDirectoryFailed).toMatch(/directory/i);
  });

  it("settings.selectFileFailed is only used by the import file-selection path", () => {
    const users = Object.entries(sources).filter(([, code]) =>
      code.includes('"settings.selectFileFailed"'),
    );
    expect(users.map(([file]) => file)).toEqual([
      "../../src/hooks/useImportExport.ts",
    ]);
    expect(users[0][1].split('"settings.selectFileFailed"').length - 1).toBe(1);
  });
});
