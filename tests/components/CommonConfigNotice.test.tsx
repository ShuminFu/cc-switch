import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CommonConfigNotice } from "@/components/providers/forms/shell/ShellDialogs";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";

const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastError(...args),
    success: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

let patches: unknown[] = [];
let saves = 0;

const renderNotice = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <CommonConfigNotice enabled />
    </QueryClientProvider>,
  );

// F1-17 (CCS-085)
describe("CommonConfigNotice", () => {
  beforeEach(() => {
    patches = [];
    saves = 0;
    toastError.mockReset();
    setSettings({ commonConfigConfirmed: false });
    server.use(
      http.post("http://tauri.local/save_settings", () => {
        saves += 1;
        return HttpResponse.json(true);
      }),
    );
  });

  for (const button of ["Got it", "Cancel"]) {
    it(`closes on "${button}" and shows an error toast when saving fails`, async () => {
      server.use(
        http.post("http://tauri.local/patch_settings", async ({ request }) => {
          patches.push(await request.json());
          return HttpResponse.json("read-only settings", { status: 500 });
        }),
      );
      renderNotice();
      expect(
        await screen.findByText("About Common Config"),
      ).toBeInTheDocument();
      const target =
        button === "Got it"
          ? screen.getByRole("button", { name: "Got it" })
          : screen.getByRole("button", { name: "Cancel" });
      fireEvent.click(target);
      await waitFor(() =>
        expect(screen.queryByText("About Common Config")).toBeNull(),
      );
      await waitFor(() => expect(toastError).toHaveBeenCalledTimes(1));
      expect(saves).toBe(0);
    });
  }

  it("persists only commonConfigConfirmed through patch_settings", async () => {
    server.use(
      http.post("http://tauri.local/patch_settings", async ({ request }) => {
        patches.push(await request.json());
        return HttpResponse.json(true);
      }),
    );
    renderNotice();
    fireEvent.click(await screen.findByRole("button", { name: "Got it" }));
    await waitFor(() => expect(patches).toHaveLength(1));
    expect(patches[0]).toEqual({ patch: { commonConfigConfirmed: true } });
    expect(saves).toBe(0);
    expect(toastError).not.toHaveBeenCalled();
  });
});
