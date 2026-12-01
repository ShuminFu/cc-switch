import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { toast } from "sonner";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { server } from "../msw/server";

const TAURI = "http://tauri.local";

function renderForm() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <TooltipProvider>
        <ProviderForm
          appId="claude"
          submitLabel="save"
          onSubmit={vi.fn()}
          onCancel={vi.fn()}
        />
      </TooltipProvider>
    </QueryClientProvider>,
  );
}

function capturePatches(status = 200) {
  const patches: unknown[] = [];
  server.use(
    http.post(`${TAURI}/patch_settings`, async ({ request }) => {
      patches.push(((await request.json()) as { patch: unknown }).patch);
      return status === 200
        ? HttpResponse.json(true)
        : new HttpResponse("disk full", { status });
    }),
  );
  return patches;
}

describe("common-config notice (CCS-530)", () => {
  afterEach(() => vi.restoreAllMocks());

  it("Cancel hides the notice without recording it as read", async () => {
    const patches = capturePatches();
    renderForm();

    // CCS-1401: query inside the dialog; the form has its own Cancel
    // button until Radix hides content outside the dialog.
    const dialog = await screen.findByRole("dialog", {
      name: "confirm.commonConfig.title",
    });
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );

    await waitFor(() =>
      expect(screen.queryByText("confirm.commonConfig.title")).toBeNull(),
    );
    expect(patches).toEqual([]);
  });

  it("Confirm records the notice as read", async () => {
    const patches = capturePatches();
    renderForm();

    fireEvent.click(
      await screen.findByRole("button", {
        name: "confirm.commonConfig.confirm",
      }),
    );

    await waitFor(() =>
      expect(patches).toEqual([{ commonConfigConfirmed: true }]),
    );
  });

  it("a failed save is reported to the user", async () => {
    capturePatches(500);
    const toastError = vi.spyOn(toast, "error");
    vi.spyOn(console, "error").mockImplementation(() => {});
    renderForm();

    fireEvent.click(
      await screen.findByRole("button", {
        name: "confirm.commonConfig.confirm",
      }),
    );

    await waitFor(() =>
      expect(toastError).toHaveBeenCalledWith(
        expect.stringContaining("confirm.commonConfig.saveFailed"),
      ),
    );
  });
});
