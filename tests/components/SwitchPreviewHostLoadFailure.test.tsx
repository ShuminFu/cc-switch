import { act, render, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

// The dialog chunk fails to load (e.g. a stale chunk after an update).
vi.mock("@/components/providers/SwitchPreviewDialog", () => {
  throw new Error("Failed to fetch dynamically imported module");
});
const toastMock = vi.hoisted(() => ({ error: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

import { SwitchPreviewHost } from "@/components/providers/SwitchPreviewHost";
import { confirmSwitch } from "@/lib/switchPreviewGate";

describe("switch preview host: failing dialog chunk (CCS-1035)", () => {
  it("resolves false with an error toast", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(<SwitchPreviewHost />);
    let result: Promise<boolean> | undefined;
    await act(async () => {
      result = confirmSwitch("always", "claude", "p", "P");
    });
    await expect(result).resolves.toBe(false);
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "notifications.switchPreviewUnavailable",
      ),
    );
  });
});
