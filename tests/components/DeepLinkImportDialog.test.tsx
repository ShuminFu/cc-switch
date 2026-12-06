import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, it, expect, vi } from "vitest";
import { toast } from "sonner";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

const TAKE_PENDING_URL = "http://tauri.local/take_pending_deeplink";
const TAKE_PENDING_ERROR_URL = "http://tauri.local/take_pending_deeplink_error";

const providerRequest = (name: string): DeepLinkImportRequest => ({
  version: "v1",
  resource: "provider",
  app: "claude",
  name,
  endpoint: "https://api.example.com",
  apiKey: "sk-x",
});

/**
 * Mirrors the backend pending slot: `handle_deeplink_url` stores the request
 * before emitting `deeplink-import`, and `take_pending_deeplink` returns it once.
 */
const installPendingSlot = (initial: DeepLinkImportRequest | null) => {
  const slot = { pending: initial, takeCalls: 0 };
  server.use(
    http.post(TAKE_PENDING_URL, () => {
      slot.takeCalls += 1;
      const pending = slot.pending;
      slot.pending = null;
      return HttpResponse.json(pending);
    }),
  );
  return slot;
};

/** Mirrors the backend slot for a parse error buffered by `handle_deeplink_url`. */
const installPendingErrorSlot = (initial: string | null) => {
  const slot = { pending: initial, takeCalls: 0 };
  server.use(
    http.post(TAKE_PENDING_ERROR_URL, () => {
      slot.takeCalls += 1;
      const pending = slot.pending;
      slot.pending = null;
      return HttpResponse.json(pending);
    }),
  );
  return slot;
};

const renderDialog = () => {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={queryClient}>
      <DeepLinkImportDialog />
    </QueryClientProvider>,
  );
};

describe("DeepLinkImportDialog", () => {
  it("shows a request handled before the dialog subscribed (cold start pull)", async () => {
    const slot = installPendingSlot(providerRequest("Cold Start"));

    renderDialog();

    expect(await screen.findByText("Cold Start")).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(slot.pending).toBeNull();
  });

  it("stays closed when nothing is pending", async () => {
    const slot = installPendingSlot(null);

    renderDialog();

    await waitFor(() => expect(slot.takeCalls).toBe(1));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("opens on a live event and does not re-open it after a remount", async () => {
    const slot = installPendingSlot(null);

    const { unmount } = renderDialog();
    await waitFor(() => expect(slot.takeCalls).toBe(1));

    const live = providerRequest("Live");
    slot.pending = live;
    act(() => {
      emitTauriEvent("deeplink-import", live);
    });

    expect(await screen.findByText("Live")).toBeInTheDocument();
    await waitFor(() => expect(slot.takeCalls).toBe(2));
    expect(slot.pending).toBeNull();

    unmount();
    renderDialog();

    await waitFor(() => expect(slot.takeCalls).toBe(3));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows a parse error handled before the dialog subscribed (cold start pull)", async () => {
    installPendingSlot(null);
    const errorSlot = installPendingErrorSlot("Unsupported resource type: foo");

    renderDialog();

    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("deeplink.parseError", {
        description: "Unsupported resource type: foo",
      }),
    );
    expect(toast.error).toHaveBeenCalledTimes(1);
    expect(errorSlot.pending).toBeNull();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("drops the buffered copy of a live parse error so a remount does not repeat it", async () => {
    installPendingSlot(null);
    const errorSlot = installPendingErrorSlot(null);

    const { unmount } = renderDialog();
    await waitFor(() => expect(errorSlot.takeCalls).toBe(1));

    errorSlot.pending = "Unsupported protocol version: v9";
    act(() => {
      emitTauriEvent("deeplink-error", {
        url: "ccswitch://v9/import",
        error: "Unsupported protocol version: v9",
      });
    });

    expect(toast.error).toHaveBeenCalledWith("deeplink.parseError", {
      description: "Unsupported protocol version: v9",
    });
    await waitFor(() => expect(errorSlot.takeCalls).toBe(2));
    expect(errorSlot.pending).toBeNull();

    unmount();
    renderDialog();

    await waitFor(() => expect(errorSlot.takeCalls).toBe(3));
    expect(toast.error).toHaveBeenCalledTimes(1);
  });
});
