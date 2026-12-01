import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const getCrashReport = vi.hoisted(() => vi.fn());
const exportBundle = vi.hoisted(() => vi.fn());
const settingsMocks = vi.hoisted(() => ({
  openExternal: vi.fn(),
  openAppConfigFolder: vi.fn(),
  saveFileDialog: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("@/lib/api/doctor", () => ({
  doctorApi: { getCrashReport, exportBundle },
}));
vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return { ...actual, settingsApi: settingsMocks };
});

import { CrashRecoveryDialog } from "@/components/doctor/CrashRecoveryDialog";

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={new QueryClient()}>
    {children}
  </QueryClientProvider>
);

describe("CrashRecoveryDialog (PLAT-F4)", () => {
  beforeEach(() => {
    getCrashReport.mockResolvedValue({
      logTail: "frame 0\nframe 1",
      issueUrl: "https://github.com/farion1231/cc-switch/issues/new?title=x",
    });
    settingsMocks.saveFileDialog.mockResolvedValue("/tmp/d.zip");
    exportBundle.mockResolvedValue({ path: "/tmp/d.zip", entries: [] });
  });

  it("is hidden without a crash summary", () => {
    render(<CrashRecoveryDialog summary={null} onClose={vi.fn()} />, {
      wrapper,
    });
    expect(screen.queryByText("crash.lastRunTitle")).toBeNull();
  });

  it("shows the summary and the crash log on demand", async () => {
    render(
      <CrashRecoveryDialog
        summary={"thread 'main' panicked\nmore"}
        onClose={vi.fn()}
      />,
      { wrapper },
    );
    expect(screen.getByText("thread 'main' panicked")).toBeInTheDocument();
    fireEvent.click(screen.getByText("crash.view"));
    expect(await screen.findByTestId("crash-log-tail")).toHaveTextContent(
      "frame 0",
    );
    expect(getCrashReport).toHaveBeenCalledWith("thread 'main' panicked\nmore");
  });

  it("opens the prefilled issue and exports a bundle", async () => {
    const onClose = vi.fn();
    render(<CrashRecoveryDialog summary="boom" onClose={onClose} />, {
      wrapper,
    });
    fireEvent.click(screen.getByText("crash.openIssue"));
    await waitFor(() =>
      expect(settingsMocks.openExternal).toHaveBeenCalledWith(
        "https://github.com/farion1231/cc-switch/issues/new?title=x",
      ),
    );

    fireEvent.click(screen.getByText("crash.exportBundle"));
    await waitFor(() =>
      expect(exportBundle).toHaveBeenCalledWith("/tmp/d.zip", null),
    );

    fireEvent.click(screen.getAllByText("common.close")[0]);
    expect(onClose).toHaveBeenCalled();
  });
});
