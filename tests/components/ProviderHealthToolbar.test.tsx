import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";

const toastSuccess = vi.fn();
const toastWarning = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...a: unknown[]) => toastSuccess(...a),
    warning: (...a: unknown[]) => toastWarning(...a),
  },
}));

import {
  ProviderHealthToolbar,
  runWithConcurrency,
} from "@/components/providers/ProviderHealthToolbar";

describe("runWithConcurrency", () => {
  it("keeps input order and never exceeds the limit", async () => {
    let active = 0;
    let peak = 0;
    const out = await runWithConcurrency([5, 1, 4, 2, 3], 2, async (n) => {
      active++;
      peak = Math.max(peak, active);
      await new Promise((r) => setTimeout(r, n));
      active--;
      return n * 10;
    });
    expect(out).toEqual([50, 10, 40, 20, 30]);
    expect(peak).toBeLessThanOrEqual(2);
    expect(await runWithConcurrency([], 3, async (n: number) => n)).toEqual([]);
  });
});

describe("ProviderHealthToolbar (UX-F3)", () => {
  it("tests every target silently and summarises once", async () => {
    const check = vi.fn(async (id: string) =>
      id === "bad"
        ? ({ status: "failed" } as never)
        : ({ status: "operational" } as never),
    );
    render(
      <ProviderHealthToolbar
        targets={[
          { id: "a", name: "A" },
          { id: "bad", name: "Bad" },
        ]}
        check={check}
        sortByHealth={false}
        onSortByHealthChange={vi.fn()}
      />,
    );
    const [testAll] = screen.getAllByRole("button");
    fireEvent.click(testAll);
    await waitFor(() => expect(toastWarning).toHaveBeenCalledTimes(1));
    expect(check).toHaveBeenCalledTimes(2);
    for (const call of check.mock.calls as unknown[][]) {
      expect(call[2]).toEqual({ silent: true });
    }
    expect(toastSuccess).not.toHaveBeenCalled();
  });

  it("toggles sort by health", () => {
    const onChange = vi.fn();
    render(
      <ProviderHealthToolbar
        targets={[]}
        check={vi.fn()}
        sortByHealth={false}
        onSortByHealthChange={onChange}
      />,
    );
    const sort = screen.getAllByRole("button")[1];
    expect(sort.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(sort);
    expect(onChange).toHaveBeenCalledWith(true);
  });
});
