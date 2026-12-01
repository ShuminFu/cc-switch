import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  UsageExportDialog,
  usageExportFileName,
} from "@/components/usage/UsageExportDialog";

const saveFileDialogMock = vi.hoisted(() => vi.fn());
const exportUsageMock = vi.hoisted(() => vi.fn());
const toastSuccess = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock("sonner", () => ({
  toast: { success: toastSuccess, error: vi.fn() },
}));

vi.mock("@/lib/api/settings", () => ({
  settingsApi: { saveFileDialog: saveFileDialogMock },
}));

vi.mock("@/lib/api/usageInsights", async () => {
  const actual = await vi.importActual<
    typeof import("@/lib/api/usageInsights")
  >("@/lib/api/usageInsights");
  return {
    ...actual,
    usageInsightsApi: { exportUsage: exportUsageMock },
  };
});

const scope = {
  startDate: 100,
  endDate: 200,
  appType: "claude",
  providerName: null,
  model: null,
};

describe("UsageExportDialog", () => {
  beforeEach(() => {
    saveFileDialogMock.mockReset();
    exportUsageMock.mockReset();
    toastSuccess.mockReset();
  });

  it("builds a dated default file name", () => {
    expect(usageExportFileName("daily", "json", new Date(2026, 0, 5))).toBe(
      "cc-switch-usage-daily-2026-01-05.json",
    );
  });

  it("asks for a file then exports the current scope", async () => {
    saveFileDialogMock.mockResolvedValue("/tmp/out.json");
    exportUsageMock.mockResolvedValue({ rows: 3, filePath: "/tmp/out.json" });

    render(<UsageExportDialog getScope={() => scope} />);
    fireEvent.click(screen.getByText("usageInsights.export.button"));
    fireEvent.click(screen.getByText("JSON"));
    fireEvent.click(
      screen.getByLabelText("usageInsights.export.includeSuperseded"),
    );
    fireEvent.click(screen.getByText("usageInsights.export.save"));

    await waitFor(() => expect(exportUsageMock).toHaveBeenCalledTimes(1));
    expect(saveFileDialogMock.mock.calls[0][1]).toEqual({
      name: "JSON",
      extensions: ["json"],
    });
    expect(exportUsageMock).toHaveBeenCalledWith({
      format: "json",
      dataset: "requests",
      scope,
      includeSuperseded: true,
      filePath: "/tmp/out.json",
    });
    expect(toastSuccess).toHaveBeenCalled();
  });

  it("does nothing when the save dialog is cancelled", async () => {
    saveFileDialogMock.mockResolvedValue(null);
    render(<UsageExportDialog getScope={() => scope} />);
    fireEvent.click(screen.getByText("usageInsights.export.button"));
    fireEvent.click(screen.getByText("usageInsights.export.save"));
    await waitFor(() => expect(saveFileDialogMock).toHaveBeenCalled());
    expect(exportUsageMock).not.toHaveBeenCalled();
  });
});
