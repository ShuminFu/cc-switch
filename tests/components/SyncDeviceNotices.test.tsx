import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "i18next";
import {
  DEVICE_LOCAL_NOTICE_KEY,
  SyncDeviceNotices,
} from "@/components/settings/cloudSync/SyncDeviceNotices";
import { mockInvoke } from "../msw/invokeRecorder";

const toast = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast }));

const tr = (key: string, options?: Record<string, unknown>) =>
  i18n.t(key, options);

// CCS-024: device-local settings notice and the credential export escape hatch.
describe("SyncDeviceNotices", () => {
  beforeEach(() => {
    localStorage.removeItem(DEVICE_LOCAL_NOTICE_KEY);
  });

  it("explains device-local settings once and remembers the dismissal", () => {
    const { unmount } = render(<SyncDeviceNotices />);
    expect(
      screen.getByText(tr("settings.webdavSync.deviceLocalTitle")),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", {
        name: tr("settings.webdavSync.deviceLocalDismiss"),
      }),
    );
    expect(
      screen.queryByText(tr("settings.webdavSync.deviceLocalTitle")),
    ).not.toBeInTheDocument();
    unmount();

    render(<SyncDeviceNotices />);
    expect(
      screen.queryByText(tr("settings.webdavSync.deviceLocalTitle")),
    ).not.toBeInTheDocument();
  });

  it("exports the sync credentials only after confirmation", async () => {
    const { calls } = mockInvoke({
      export_sync_credentials_to_settings_file: 3,
    });
    render(<SyncDeviceNotices />);

    fireEvent.click(
      screen.getByRole("button", {
        name: tr("settings.webdavSync.exportCredentials"),
      }),
    );
    expect(calls).toHaveLength(0);
    expect(
      screen.getByText(tr("settings.webdavSync.exportCredentialsConfirmTitle")),
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", {
        name: tr("settings.webdavSync.exportCredentialsConfirm"),
      }),
    );
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        tr("settings.webdavSync.exportCredentialsDone", { count: 3 }),
      ),
    );
    expect(calls.map((c) => c.command)).toEqual([
      "export_sync_credentials_to_settings_file",
    ]);
  });

  it("reports a failed export", async () => {
    mockInvoke({
      export_sync_credentials_to_settings_file: () => {
        throw new Error("disk full");
      },
    });
    render(<SyncDeviceNotices />);
    fireEvent.click(
      screen.getByRole("button", {
        name: tr("settings.webdavSync.exportCredentials"),
      }),
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: tr("settings.webdavSync.exportCredentialsConfirm"),
      }),
    );
    await waitFor(() => expect(toast.error).toHaveBeenCalled());
    expect(String(toast.error.mock.calls[0][0])).toContain("disk full");
  });
});
