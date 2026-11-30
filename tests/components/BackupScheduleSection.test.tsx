import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMock = vi.hoisted(() => ({
  status: vi.fn(),
  runNow: vi.fn(),
  importEncrypted: vi.fn(),
}));
vi.mock("@/lib/api/backupSchedule", () => ({ backupScheduleApi: apiMock }));

import { BackupScheduleSection } from "@/components/settings/BackupScheduleSection";

function wrap(children: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  );
}

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
});

describe("BackupScheduleSection (CCS-721)", () => {
  it("shows the last backup and remote upload status", async () => {
    apiMock.status.mockResolvedValue({
      lastBackupAt: "2026-01-05T08:00:00Z",
      lastRemoteAt: "2026-01-05T08:00:01Z",
      lastRemoteTarget: "webdav",
      nextDueAt: "2026-01-06T08:00:00Z",
    });
    wrap(<BackupScheduleSection remoteUpload onRemoteUploadChange={vi.fn()} />);
    await waitFor(() =>
      expect(screen.getByTestId("backup-last-remote")).toHaveTextContent(
        "webdav",
      ),
    );
    expect(screen.getByTestId("backup-last")).not.toHaveTextContent(
      "settings.backupSchedule.never",
    );
  });

  it("toggles remote upload and runs a backup now", async () => {
    apiMock.status.mockResolvedValue({});
    apiMock.runNow.mockResolvedValue({ lastBackupAt: "2026-01-05T08:00:00Z" });
    const onChange = vi.fn();
    wrap(
      <BackupScheduleSection
        remoteUpload={false}
        onRemoteUploadChange={onChange}
      />,
    );
    expect(screen.getByTestId("backup-last")).toHaveTextContent(
      "settings.backupSchedule.never",
    );
    fireEvent.click(screen.getByRole("switch"));
    expect(onChange).toHaveBeenCalledWith(true);
    fireEvent.click(screen.getByText("settings.backupSchedule.runNow"));
    await waitFor(() => expect(apiMock.runNow).toHaveBeenCalled());
  });
});
