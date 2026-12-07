import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";
import type { EnvConflict } from "@/types/env";
import { server } from "../msw/server";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

const TAURI = "http://tauri.local";
const BACKUP_PATH = "/home/u/.cc-switch/backups/env-backup-1.json";

const conflict: EnvConflict = {
  varName: "ANTHROPIC_API_KEY",
  varValue: "sk-test",
  sourceType: "file",
  sourcePath: "/home/u/.zshrc:3",
};

interface ToastAction {
  label: string;
  onClick: () => void;
}

/** Records the payloads of `command` and answers with `respond`. */
const capture = (command: string, respond: () => Response) => {
  const payloads: unknown[] = [];
  server.use(
    http.post(`${TAURI}/${command}`, async ({ request }) => {
      payloads.push(await request.json());
      return respond();
    }),
  );
  return payloads;
};

/** Deletes the single conflict through the banner and returns the toast's action. */
const deleteAndGetUndoAction = async (props: {
  onDeleted?: () => void;
  onRestored?: () => void;
}) => {
  const deletePayloads = capture("delete_env_vars", () =>
    HttpResponse.json({
      backupPath: BACKUP_PATH,
      timestamp: "1",
      conflicts: [conflict],
    }),
  );

  const { unmount } = render(
    <EnvWarningBanner
      conflicts={[conflict]}
      onDismiss={vi.fn()}
      onDeleted={props.onDeleted ?? vi.fn()}
      onRestored={props.onRestored}
    />,
  );

  fireEvent.click(screen.getByRole("button", { name: /env.actions.expand/ }));
  fireEvent.click(screen.getByRole("checkbox", { name: conflict.varName }));
  fireEvent.click(
    screen.getByRole("button", { name: /env.actions.deleteSelected/ }),
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "env.confirm.confirm" }),
  );

  await waitFor(() => expect(toast.success).toHaveBeenCalledTimes(1));
  expect(deletePayloads).toEqual([{ conflicts: [conflict] }]);

  const [message, options] = vi.mocked(toast.success).mock.calls[0] as [
    string,
    { action: ToastAction; duration: number },
  ];
  expect(message).toBe("env.delete.success");
  expect(options.duration).toBe(10000);
  expect(options.action.label).toBe("env.restore.action");
  return { action: options.action, unmount };
};

describe("EnvWarningBanner", () => {
  it("offers an undo action that restores the backup of a deletion", async () => {
    const onDeleted = vi.fn();
    const onRestored = vi.fn();
    const { action, unmount } = await deleteAndGetUndoAction({
      onDeleted,
      onRestored,
    });
    expect(onDeleted).toHaveBeenCalledTimes(1);

    const restorePayloads = capture("restore_env_backup", () =>
      HttpResponse.json(null),
    );
    // The toast outlives the banner, which the app hides once nothing is left.
    unmount();
    action.onClick();

    await waitFor(() => expect(onRestored).toHaveBeenCalledTimes(1));
    expect(restorePayloads).toEqual([{ backupPath: BACKUP_PATH }]);
    expect(toast.success).toHaveBeenLastCalledWith(
      "env.restore.success",
      expect.anything(),
    );
    expect(toast.error).not.toHaveBeenCalled();
  });

  it("shows the backend error when the restore fails", async () => {
    const onRestored = vi.fn();
    const { action } = await deleteAndGetUndoAction({ onRestored });

    const restorePayloads = capture(
      "restore_env_backup",
      () => new HttpResponse("拒绝修改 /etc/profile", { status: 500 }),
    );
    action.onClick();

    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("env.restore.error", {
        description: expect.stringContaining("拒绝修改 /etc/profile"),
      }),
    );
    expect(restorePayloads).toEqual([{ backupPath: BACKUP_PATH }]);
    expect(onRestored).not.toHaveBeenCalled();
  });
});
