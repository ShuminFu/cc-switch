import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import type { EnvConflict } from "@/types/env";
import { server } from "../msw/server";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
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
    toastWarningMock.mockReset();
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

  it("disables process-environment entries and explains why (CCS-135)", () => {
    const inherited: EnvConflict = {
      varName: "OPENAI_API_KEY",
      varValue: "sk-env",
      sourceType: "system",
      sourcePath: "Process Environment",
      deletable: false,
    };
    render(
      <EnvWarningBanner
        conflicts={[conflict, inherited]}
        onDismiss={() => {}}
        onDeleted={() => {}}
      />,
    );
    fireEvent.click(screen.getByText("env.actions.expand"));

    expect(screen.getByLabelText("OPENAI_API_KEY")).toBeDisabled();
    expect(screen.getByLabelText("ANTHROPIC_API_KEY")).not.toBeDisabled();
    expect(screen.getByText("env.source.inheritedHint")).toBeInTheDocument();
  });

  it("explains that system-wide entries need an administrator (CCS-285)", () => {
    const systemWide: EnvConflict = {
      varName: "OPENAI_BASE_URL",
      varValue: "https://example.invalid",
      sourceType: "system",
      sourcePath:
        "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
      deletable: false,
      app: "codex",
    };
    render(
      <EnvWarningBanner
        conflicts={[systemWide]}
        onDismiss={() => {}}
        onDeleted={() => {}}
      />,
    );
    fireEvent.click(screen.getByText("env.actions.expand"));

    expect(screen.getByLabelText("OPENAI_BASE_URL")).toBeDisabled();
    expect(
      screen.getByText("env.source.adminRequiredHint"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("env.source.inheritedHint"),
    ).not.toBeInTheDocument();
  });

  it("tells the user to edit rc files CC Switch cannot rewrite (CCS-290)", () => {
    const readOnly: EnvConflict = {
      varName: "ANTHROPIC_BASE_URL",
      varValue: "https://example.invalid",
      sourceType: "file",
      sourcePath: "/etc/zshenv:4",
      deletable: false,
      app: "claude",
    };
    render(
      <EnvWarningBanner
        conflicts={[conflict, readOnly]}
        onDismiss={() => {}}
        onDeleted={() => {}}
      />,
    );
    fireEvent.click(screen.getByText("env.actions.expand"));

    expect(screen.getByLabelText("ANTHROPIC_BASE_URL")).toBeDisabled();
    expect(screen.getByLabelText("ANTHROPIC_API_KEY")).not.toBeDisabled();
    expect(screen.getByText("env.source.readOnlyFileHint")).toBeInTheDocument();
    expect(
      screen.queryByText("env.source.inheritedHint"),
    ).not.toBeInTheDocument();
  });

  it("sends each conflict back with the app it was scanned for (CCS-285)", async () => {
    const deleteBodies: unknown[] = [];
    server.use(
      http.post("http://tauri.local/delete_env_vars", async ({ request }) => {
        deleteBodies.push(await request.json());
        return HttpResponse.json({
          backupPath: BACKUP_PATH,
          timestamp: "20260101_000000",
          conflicts: [conflict],
        });
      }),
    );
    const scanned: EnvConflict = { ...conflict, app: "claude" };
    render(
      <EnvWarningBanner
        conflicts={[scanned]}
        onDismiss={() => {}}
        onDeleted={() => {}}
      />,
    );

    fireEvent.click(screen.getByText("env.actions.expand"));
    fireEvent.click(screen.getByLabelText("ANTHROPIC_API_KEY"));
    fireEvent.click(screen.getByText("env.actions.deleteSelected"));
    fireEvent.click(screen.getByText("env.confirm.confirm"));

    await waitFor(() =>
      expect(deleteBodies).toEqual([{ conflicts: [scanned] }]),
    );
  });

  it("tells the user to restart when the variable stays in the session (CCS-135)", async () => {
    server.use(
      http.post("http://tauri.local/delete_env_vars", () =>
        HttpResponse.json({
          backupPath: BACKUP_PATH,
          timestamp: "20260101_000000",
          conflicts: [conflict],
          restartRequired: true,
        }),
      ),
    );
    render(
      <EnvWarningBanner
        conflicts={[conflict]}
        onDismiss={() => {}}
        onDeleted={() => {}}
      />,
    );

    fireEvent.click(screen.getByText("env.actions.expand"));
    fireEvent.click(screen.getByLabelText("ANTHROPIC_API_KEY"));
    fireEvent.click(screen.getByText("env.actions.deleteSelected"));
    fireEvent.click(screen.getByText("env.confirm.confirm"));

    await waitFor(() =>
      expect(toastWarningMock).toHaveBeenCalledWith(
        "env.delete.restartRequired",
        expect.anything(),
      ),
    );
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });
});
