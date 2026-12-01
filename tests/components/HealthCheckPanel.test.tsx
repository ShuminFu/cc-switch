import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { HealthCheckPanel } from "@/components/settings/HealthCheckPanel";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && "path" in options ? `${key}:${options.path}` : key,
  }),
}));

const { healthApiMock } = vi.hoisted(() => ({
  healthApiMock: {
    run: vi.fn(),
    reportText: vi.fn(),
    fixPermissions: vi.fn(),
    exportDiagnostics: vi.fn(),
  },
}));

vi.mock("@/lib/api/health", () => ({ healthApi: healthApiMock }));
vi.mock("@/lib/api/proxy", () => ({ proxyApi: {} }));

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <HealthCheckPanel />
    </QueryClientProvider>,
  );
}

describe("HealthCheckPanel diagnostics (FEAT-12)", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    healthApiMock.run.mockResolvedValue({
      appVersion: "3.17.0",
      os: "linux",
      generatedAt: "now",
      checks: [],
    });
    healthApiMock.exportDiagnostics.mockReset();
  });

  it("exports the diagnostics bundle and reports where it was saved", async () => {
    healthApiMock.exportDiagnostics.mockResolvedValue("/tmp/diag.zip");
    renderPanel();
    fireEvent.click(
      screen.getByRole("button", { name: /settings.health.exportDiagnostics/ }),
    );
    await waitFor(() => {
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.health.diagnosticsSaved:/tmp/diag.zip",
      );
    });
  });

  it("does nothing when the save dialog is cancelled", async () => {
    healthApiMock.exportDiagnostics.mockResolvedValue(null);
    renderPanel();
    fireEvent.click(
      screen.getByRole("button", { name: /settings.health.exportDiagnostics/ }),
    );
    await waitFor(() => {
      expect(healthApiMock.exportDiagnostics).toHaveBeenCalledTimes(1);
    });
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });
});
