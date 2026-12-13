import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import type { EnvConflict } from "@/types/env";
import { server } from "../msw/server";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: vi.fn(),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const conflict: EnvConflict = {
  varName: "ANTHROPIC_API_KEY",
  varValue: "sk-test",
  sourceType: "file",
  sourcePath: "/home/u/.zshrc:3",
};

const BACKUP_PATH =
  "/home/u/.cc-switch/backups/env-backup-20260101_000000.json";

describe("EnvWarningBanner", () => {
  const restoreBodies: unknown[] = [];

  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    restoreBodies.length = 0;
    server.use(
      http.post("http://tauri.local/delete_env_vars", () =>
        HttpResponse.json({
          backupPath: BACKUP_PATH,
          timestamp: "20260101_000000",
          conflicts: [conflict],
        }),
      ),
      http.post(
        "http://tauri.local/restore_env_backup",
        async ({ request }) => {
          restoreBodies.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
  });

  it("offers a Restore action that restores the backup it just created", async () => {
    const onDeleted = vi.fn();
    render(
      <EnvWarningBanner
        conflicts={[conflict]}
        onDismiss={() => {}}
        onDeleted={onDeleted}
      />,
    );

    fireEvent.click(screen.getByText("env.actions.expand"));
    fireEvent.click(screen.getByLabelText("ANTHROPIC_API_KEY"));
    fireEvent.click(screen.getByText("env.actions.deleteSelected"));
    fireEvent.click(screen.getByText("env.confirm.confirm"));

    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalledTimes(1));
    expect(onDeleted).toHaveBeenCalledTimes(1);
    const [, options] = toastSuccessMock.mock.calls[0] as [
      string,
      { action: { label: string; onClick: () => void } },
    ];
    expect(options.action.label).toBe("env.restore.action");

    options.action.onClick();

    await waitFor(() =>
      expect(restoreBodies).toEqual([{ backupPath: BACKUP_PATH }]),
    );
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenLastCalledWith("env.restore.success"),
    );
    expect(onDeleted).toHaveBeenCalledTimes(2);
    expect(toastErrorMock).not.toHaveBeenCalled();
  });
});
