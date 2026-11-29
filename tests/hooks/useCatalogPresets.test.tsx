import { describe, it, expect, vi } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

const get = vi.fn();
vi.mock("@/lib/api/catalog", () => ({ catalogApi: { get: () => get() } }));

import { useCatalogPresets } from "@/hooks/useCatalogPresets";

function wrapper({ children }: { children: ReactNode }) {
  return (
    <QueryClientProvider client={new QueryClient()}>
      {children}
    </QueryClientProvider>
  );
}

describe("FEAT-08: catalog presets", () => {
  it("appends remote presets that are not bundled, with catalog- ids", async () => {
    get.mockResolvedValue({
      source: "remote",
      version: 3,
      generatedAt: "x",
      presets: {
        claude: [
          { name: "Bundled One", settingsConfig: {} },
          { name: "New Vendor", settingsConfig: {} },
        ],
        codex: [{ name: "Other App", settingsConfig: {} }],
      },
    });
    const bundled = ["bundled one"];
    const { result } = renderHook(
      () => useCatalogPresets<{ name: string }>("claude", bundled),
      { wrapper },
    );
    await waitFor(() => expect(result.current).toHaveLength(1));
    expect(result.current[0].preset.name).toBe("New Vendor");
    expect(result.current[0].id).toMatch(/^catalog-/);
  });
});
