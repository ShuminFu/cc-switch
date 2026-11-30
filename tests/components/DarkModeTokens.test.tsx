import fs from "node:fs";
import path from "node:path";
import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Skeleton } from "@/components/ui/skeleton";

const root = path.resolve(__dirname, "../..");
const read = (file: string) => fs.readFileSync(path.join(root, file), "utf8");

describe("dark-mode colours use theme tokens (CCS-530)", () => {
  it("Skeleton uses the muted token, not a fixed light grey", () => {
    const { container } = render(<Skeleton className="h-4" />);
    const el = container.firstElementChild!;
    expect(el.className).toContain("bg-muted");
    expect(el.className).not.toMatch(/bg-gray-\d+/);
  });

  it.each([
    "src/components/usage/RequestLogTable.tsx",
    "src/components/usage/ModelStatsTable.tsx",
    "src/components/usage/ProviderStatsTable.tsx",
    "src/components/usage/RequestDetailPanel.tsx",
  ])("%s loading state uses <Skeleton/>", (file) => {
    const source = read(file);
    expect(source).not.toContain("bg-gray-100");
    expect(source).toContain("<Skeleton");
  });

  it.each([
    "src/components/providers/forms/EndpointSpeedTest.tsx",
    "src/components/settings/LogConfigPanel.tsx",
  ])("%s has no light-only grey text", (file) => {
    // A grey text colour without a dark: variant is unreadable in dark mode.
    const lightOnly = read(file)
      .split("\n")
      .filter(
        (line) => /\btext-gray-[45]00\b/.test(line) && !/dark:text-/.test(line),
      );
    expect(lightOnly).toEqual([]);
  });
});
