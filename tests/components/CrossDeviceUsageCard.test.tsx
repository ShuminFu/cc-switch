import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { CrossDeviceUsageCard } from "@/components/usage/CrossDeviceUsageCard";

vi.mock("sonner", () => ({ toast: { error: vi.fn() } }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "en" },
  }),
}));

vi.mock("@/components/ui/select", () => ({
  Select: ({ value, onValueChange, children }: any) => (
    <select
      data-testid="period"
      value={value}
      onChange={(e) => onValueChange?.(e.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: ({ children }: any) => <>{children}</>,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ value, children }: any) => (
    <option value={value}>{children}</option>
  ),
}));

const { apiMock } = vi.hoisted(() => ({
  apiMock: { getCrossDeviceUsage: vi.fn(), syncRefreshRemoteUsage: vi.fn() },
}));

vi.mock("@/lib/api/usageSync", () => ({ usageSyncApi: apiMock }));

const device = (
  id: string,
  name: string,
  requests: number,
  cost: number,
  me = false,
) => ({
  deviceId: id,
  deviceName: name,
  isThisDevice: me,
  updatedAt: me ? null : "2026-11-30T10:00:00Z",
  requests,
  inputTokens: 100,
  outputTokens: 50,
  cacheReadTokens: 0,
  cacheCreationTokens: 0,
  costUsd: cost,
});

function renderCard() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <CrossDeviceUsageCard />
    </QueryClientProvider>,
  );
}

describe("CrossDeviceUsageCard (SYNC-F4)", () => {
  beforeEach(() => vi.clearAllMocks());

  it("is hidden when nothing is shared and no other device is known", async () => {
    apiMock.getCrossDeviceUsage.mockResolvedValue({
      sharingEnabled: false,
      devices: [device("me", "Desktop", 3, 1, true)],
      daily: [],
    });
    renderCard();
    await waitFor(() => expect(apiMock.getCrossDeviceUsage).toHaveBeenCalled());
    expect(screen.queryByTestId("cross-device-usage")).not.toBeInTheDocument();
  });

  it("lists every device with a total and refreshes from the remote", async () => {
    apiMock.getCrossDeviceUsage.mockResolvedValue({
      sharingEnabled: true,
      devices: [
        device("me", "Desktop", 3, 1.5, true),
        device("other", "Laptop", 7, 2.25),
      ],
      daily: [],
    });
    apiMock.syncRefreshRemoteUsage.mockResolvedValue(true);
    renderCard();
    expect(await screen.findByText("Laptop")).toBeInTheDocument();
    expect(screen.getByText("Desktop")).toBeInTheDocument();
    expect(screen.getByText("10")).toBeInTheDocument();
    expect(screen.getByText("$3.75")).toBeInTheDocument();
    expect(apiMock.getCrossDeviceUsage).toHaveBeenCalledWith(30);

    fireEvent.change(screen.getByTestId("period"), { target: { value: "7" } });
    await waitFor(() =>
      expect(apiMock.getCrossDeviceUsage).toHaveBeenCalledWith(7),
    );
    fireEvent.click(screen.getByText("crossDeviceUsage.refresh"));
    await waitFor(() =>
      expect(apiMock.syncRefreshRemoteUsage).toHaveBeenCalled(),
    );
  });
});
