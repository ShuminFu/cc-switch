/**
 * CCS-1047: Settings → About exports the diagnostics bundle.
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DiagnosticsCard } from "@/components/settings/about/DiagnosticsCard";
import { useEnLocale } from "../utils/enLocale";

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

const exportBundle = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/diagnostics", () => ({
  diagnosticsApi: { exportBundle },
}));

describe("DiagnosticsCard", () => {
  useEnLocale(["diagnostics"]);

  beforeEach(() => {
    exportBundle.mockReset();
    toastMock.success.mockReset();
    toastMock.error.mockReset();
  });

  it("exports the bundle and reports where it was saved", async () => {
    exportBundle.mockResolvedValue({
      path: "/tmp/diag.zip",
      files: ["system.json", "settings.json"],
    });
    render(<DiagnosticsCard />);
    fireEvent.click(
      screen.getByRole("button", { name: "Export diagnostics" }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "Saved 2 files to /tmp/diag.zip",
        expect.anything(),
      ),
    );
    expect(exportBundle).toHaveBeenCalledTimes(1);
  });

  it("stays quiet when the dialog is cancelled", async () => {
    exportBundle.mockResolvedValue(null);
    render(<DiagnosticsCard />);
    fireEvent.click(
      screen.getByRole("button", { name: "Export diagnostics" }),
    );
    await waitFor(() => expect(exportBundle).toHaveBeenCalled());
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Export diagnostics" }),
      ).not.toBeDisabled(),
    );
    expect(toastMock.success).not.toHaveBeenCalled();
    expect(toastMock.error).not.toHaveBeenCalled();
  });

  it("shows the error when the export fails", async () => {
    exportBundle.mockRejectedValue(new Error("disk full"));
    render(<DiagnosticsCard />);
    fireEvent.click(
      screen.getByRole("button", { name: "Export diagnostics" }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "Could not export diagnostics: disk full",
      ),
    );
  });
});
