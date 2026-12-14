import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SettingsLoadFailureBanner } from "@/components/settings/SettingsLoadFailureBanner";
import { server } from "../msw/server";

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
    t: (key: string, opts?: Record<string, string>) =>
      opts ? `${key} ${JSON.stringify(opts)}` : key,
  }),
}));

const BACKUP = "/home/u/.cc-switch/settings.json.corrupt-20260101-000000.000";

function renderBanner() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <SettingsLoadFailureBanner />
    </QueryClientProvider>,
  );
}

describe("SettingsLoadFailureBanner", () => {
  let failurePending: boolean;
  let resetCalls: number;

  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    failurePending = true;
    resetCalls = 0;
    server.use(
      http.post("http://tauri.local/get_settings_load_failure", () =>
        HttpResponse.json(
          failurePending
            ? {
                path: "/home/u/.cc-switch/settings.json",
                backupPath: BACKUP,
                error: "EOF while parsing",
              }
            : null,
        ),
      ),
      http.post("http://tauri.local/reset_settings_after_load_failure", () => {
        resetCalls += 1;
        failurePending = false;
        return HttpResponse.json(null);
      }),
    );
  });

  it("renders nothing when settings loaded fine", async () => {
    failurePending = false;
    renderBanner();
    await waitFor(() => {
      expect(
        screen.queryByTestId("settings-load-failure-banner"),
      ).not.toBeInTheDocument();
    });
  });

  it("stays visible and offers Reset, then disappears after reset", async () => {
    renderBanner();

    const banner = await screen.findByTestId("settings-load-failure-banner");
    expect(banner).toHaveTextContent("migration.settingsLoadFailedTitle");
    expect(banner).toHaveTextContent(BACKUP);

    fireEvent.click(
      screen.getByRole("button", { name: "migration.settingsLoadFailedReset" }),
    );

    await waitFor(() => expect(resetCalls).toBe(1));
    expect(toastSuccessMock).toHaveBeenCalledWith(
      "migration.settingsResetSuccess",
    );
    await waitFor(() => {
      expect(
        screen.queryByTestId("settings-load-failure-banner"),
      ).not.toBeInTheDocument();
    });
  });
});
