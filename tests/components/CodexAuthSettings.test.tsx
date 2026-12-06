import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";

import { CodexAuthSettings } from "@/components/settings/CodexAuthSettings";
import type { SettingsFormState } from "@/hooks/useSettings";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock("@/components/ui/toggle-row", () => ({
  ToggleRow: ({ title, checked, onCheckedChange }: any) => (
    <button type="button" onClick={() => onCheckedChange?.(!checked)}>
      {title}
    </button>
  ),
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({ isOpen, confirmText, onConfirm }: any) =>
    isOpen ? (
      <button type="button" onClick={() => onConfirm(true)}>
        {confirmText}
      </button>
    ) : null,
}));

const { settingsApiMock } = vi.hoisted(() => ({
  settingsApiMock: {
    hasCodexUnifyHistoryBackup: vi.fn(),
    restoreCodexUnifiedHistory: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({
  settingsApi: settingsApiMock,
}));

const settings = {
  unifyCodexSessionHistory: true,
  unifyCodexMigrateExisting: true,
} as unknown as SettingsFormState;

async function disableWithRestore() {
  const onChange = vi.fn().mockResolvedValue(true);
  render(<CodexAuthSettings settings={settings} onChange={onChange} />);
  fireEvent.click(screen.getByText("settings.unifyCodexSessionHistory"));
  const confirm = await screen.findByText(
    "confirm.unifyCodexHistoryOff.confirm",
  );
  fireEvent.click(confirm);
  await waitFor(() =>
    expect(settingsApiMock.restoreCodexUnifiedHistory).toHaveBeenCalled(),
  );
  expect(onChange).toHaveBeenCalledWith({
    unifyCodexSessionHistory: false,
    unifyCodexMigrateExisting: false,
  });
}

describe("CodexAuthSettings restore result", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    settingsApiMock.hasCodexUnifyHistoryBackup.mockResolvedValue(true);
  });

  it("warns when some session files could not be restored", async () => {
    settingsApiMock.restoreCodexUnifiedHistory.mockResolvedValue({
      restoredJsonlFiles: 3,
      restoredStateRows: 2,
      skippedFiles: 1,
      failedFiles: 1,
    });

    await disableWithRestore();

    await waitFor(() =>
      expect(toastWarningMock).toHaveBeenCalledWith(
        "settings.unifyCodexHistoryRestorePartial",
      ),
    );
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("reports success when every session file was restored", async () => {
    settingsApiMock.restoreCodexUnifiedHistory.mockResolvedValue({
      restoredJsonlFiles: 3,
      restoredStateRows: 2,
      skippedFiles: 0,
      failedFiles: 0,
    });

    await disableWithRestore();

    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.unifyCodexHistoryRestoreCompleted",
      ),
    );
    expect(toastWarningMock).not.toHaveBeenCalled();
  });
});
