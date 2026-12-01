import {
  renderHook,
  act,
  render,
  screen,
  fireEvent,
} from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { useImportExport } from "@/hooks/useImportExport";
import { ImportPassphraseDialog } from "@/components/settings/ImportPassphraseDialog";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));

const openFileDialogMock = vi.fn();
const importConfigMock = vi.fn();
const saveFileDialogMock = vi.fn();
const exportConfigMock = vi.fn();
const syncCurrentProvidersLiveMock = vi.fn();

vi.mock("@/lib/api", () => ({
  settingsApi: {
    openFileDialog: (...args: unknown[]) => openFileDialogMock(...args),
    importConfigFromFile: (...args: unknown[]) => importConfigMock(...args),
    saveFileDialog: (...args: unknown[]) => saveFileDialogMock(...args),
    exportConfigToFile: (...args: unknown[]) => exportConfigMock(...args),
    syncCurrentProvidersLive: (...args: unknown[]) =>
      syncCurrentProvidersLiveMock(...args),
  },
}));

// SEC-12: encrypted SQL exports.
describe("useImportExport passphrase flow (SEC-12)", () => {
  beforeEach(() => {
    for (const m of [
      openFileDialogMock,
      importConfigMock,
      saveFileDialogMock,
      exportConfigMock,
      syncCurrentProvidersLiveMock,
    ])
      m.mockReset();
    syncCurrentProvidersLiveMock.mockResolvedValue({ success: true });
  });

  it("asks for the passphrase of an encrypted export, then imports with it", async () => {
    openFileDialogMock.mockResolvedValue("/backup.sql");
    importConfigMock
      .mockResolvedValueOnce({
        success: false,
        passphraseRequired: true,
        message: "encrypted",
      })
      .mockResolvedValueOnce({
        success: false,
        wrongPassphrase: true,
        message: "wrong",
      })
      .mockResolvedValueOnce({ success: true, message: "ok", backupId: "b1" });
    const onImportSuccess = vi.fn();
    const { result } = renderHook(() => useImportExport({ onImportSuccess }));

    await act(async () => {
      await result.current.selectImportFile();
    });
    await act(async () => {
      await result.current.importConfig();
    });
    expect(importConfigMock).toHaveBeenLastCalledWith("/backup.sql");
    expect(result.current.passphrasePrompt).toBe("required");
    expect(result.current.status).toBe("idle");
    expect(onImportSuccess).not.toHaveBeenCalled();

    await act(async () => {
      await result.current.submitImportPassphrase("nope");
    });
    expect(importConfigMock).toHaveBeenLastCalledWith("/backup.sql", "nope");
    expect(result.current.passphrasePrompt).toBe("wrong");
    expect(onImportSuccess).not.toHaveBeenCalled();

    await act(async () => {
      await result.current.submitImportPassphrase("correct horse");
    });
    expect(importConfigMock).toHaveBeenLastCalledWith(
      "/backup.sql",
      "correct horse",
    );
    expect(result.current.passphrasePrompt).toBeNull();
    expect(result.current.backupId).toBe("b1");
    expect(onImportSuccess).toHaveBeenCalledTimes(1);
  });

  it("cancelling the prompt imports nothing", async () => {
    openFileDialogMock.mockResolvedValue("/backup.sql");
    importConfigMock.mockResolvedValue({
      success: false,
      passphraseRequired: true,
      message: "encrypted",
    });
    const { result } = renderHook(() => useImportExport());
    await act(async () => {
      await result.current.selectImportFile();
    });
    await act(async () => {
      await result.current.importConfig();
    });
    act(() => result.current.cancelImportPassphrase());
    expect(result.current.passphrasePrompt).toBeNull();
    expect(importConfigMock).toHaveBeenCalledTimes(1);
  });

  it("passes the export passphrase through, and none by default", async () => {
    saveFileDialogMock.mockResolvedValue("/out.sql");
    exportConfigMock.mockResolvedValue({ success: true, message: "ok" });
    const { result } = renderHook(() => useImportExport());
    await act(async () => {
      await result.current.exportConfig("s3cret-pass");
    });
    expect(exportConfigMock).toHaveBeenLastCalledWith(
      "/out.sql",
      "s3cret-pass",
    );
    await act(async () => {
      await result.current.exportConfig();
    });
    expect(exportConfigMock).toHaveBeenLastCalledWith("/out.sql");
  });
});

describe("ImportPassphraseDialog (SEC-12)", () => {
  it("submits the typed passphrase and shows the wrong-passphrase error", () => {
    const onSubmit = vi.fn();
    const onCancel = vi.fn();
    const { rerender } = render(
      <ImportPassphraseDialog
        prompt="required"
        busy={false}
        onSubmit={onSubmit}
        onCancel={onCancel}
      />,
    );
    const submit = screen.getByRole("button", {
      name: "settings.exportEncryption.submit",
    });
    expect(submit).toBeDisabled();
    fireEvent.change(
      screen.getByLabelText("settings.exportEncryption.passphrase"),
      {
        target: { value: "pw" },
      },
    );
    fireEvent.click(submit);
    expect(onSubmit).toHaveBeenCalledWith("pw");
    expect(screen.queryByRole("alert")).toBeNull();

    rerender(
      <ImportPassphraseDialog
        prompt="wrong"
        busy={false}
        onSubmit={onSubmit}
        onCancel={onCancel}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "settings.exportEncryption.wrong",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(onCancel).toHaveBeenCalled();
  });
});
