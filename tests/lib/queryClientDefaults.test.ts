import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { queryClient } from "@/lib/query/queryClient";

describe("query client defaults (REF-03)", () => {
  it("only refetches on focus when data is older than 30 s", () => {
    const defaults = queryClient.getDefaultOptions().queries!;
    expect(defaults.staleTime).toBe(30_000);
    expect(defaults.refetchOnWindowFocus).toBe(true);
  });

  it("keeps the provider list always fresh (tray / CLI can switch providers)", () => {
    const source = readFileSync("src/lib/query/queries.ts", "utf8");
    const providersQuery = source.slice(
      source.indexOf("export const useProvidersQuery"),
      source.indexOf(
        "queryFn:",
        source.indexOf("export const useProvidersQuery"),
      ),
    );
    expect(providersQuery).toContain("staleTime: 0");
  });
});
