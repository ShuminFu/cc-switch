import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ get: vi.fn(), patch: vi.fn() }));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));

vi.mock("@/lib/api/settings", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api/settings")>();
  return { ...actual, settingsApi: { ...actual.settingsApi, ...api } };
});
vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return { ...actual, settingsApi: { ...actual.settingsApi, ...api } };
});
vi.mock("sonner", () => ({ toast: toastMock }));

// Radix Select does not open in jsdom; a native <select> keeps the contract.
vi.mock("@/components/ui/select", () => ({
  Select: ({
    value,
    onValueChange,
    disabled,
    children,
  }: {
    value: string;
    onValueChange: (v: string) => void;
    disabled?: boolean;
    children: ReactNode;
  }) => (
    <select
      aria-label="channel"
      value={value}
      disabled={disabled}
      onChange={(e) => onValueChange(e.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: () => null,
  SelectValue: () => null,
  SelectContent: ({ children }: { children: ReactNode }) => <>{children}</>,
  SelectItem: ({ value, children }: { value: string; children: ReactNode }) => (
    <option value={value}>{children}</option>
  ),
}));

import { UpdateChannelSelect } from "@/components/settings/UpdateChannelSelect";

function renderSelect(onChanged = vi.fn()) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <UpdateChannelSelect onChanged={onChanged} />
    </QueryClientProvider>,
  );
  return onChanged;
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("UpdateChannelSelect (CCS-801)", () => {
  it("shows stable when no channel is stored", async () => {
    api.get.mockResolvedValue({ showInTray: true });
    renderSelect();
    const select = await screen.findByLabelText("channel");
    await waitFor(() => expect(select).not.toBeDisabled());
    expect(select).toHaveValue("stable");
  });

  it("patches only updateChannel and re-checks after switching to beta", async () => {
    api.get.mockResolvedValue({ updateChannel: "stable" });
    api.patch.mockResolvedValue(true);
    const onChanged = renderSelect();
    const select = await screen.findByLabelText("channel");
    await waitFor(() => expect(select).not.toBeDisabled());

    fireEvent.change(select, { target: { value: "beta" } });

    await waitFor(() => expect(onChanged).toHaveBeenCalledWith("beta"));
    expect(api.patch).toHaveBeenCalledWith({ updateChannel: "beta" });
  });

  it("reports a failed save and does not re-check", async () => {
    api.get.mockResolvedValue({ updateChannel: "beta" });
    api.patch.mockRejectedValue(new Error("disk full"));
    const onChanged = renderSelect();
    const select = await screen.findByLabelText("channel");
    await waitFor(() => expect(select).toHaveValue("beta"));

    fireEvent.change(select, { target: { value: "stable" } });

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.updateChannel.saveFailed",
      ),
    );
    expect(onChanged).not.toHaveBeenCalled();
  });
});
