import fs from "node:fs";
import { render, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProviderIcon } from "@/components/ProviderIcon";
import { icons, iconUrls } from "@/icons/extracted";
import { INLINE_ICON_NAMES, URL_ICON_NAMES } from "@/icons/extracted/iconNames";
import {
  readIconNames,
  render as renderNames,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/gen-icon-names.mjs";

describe("ProviderIcon", () => {
  it("does not re-parse its inline SVG when it re-renders", async () => {
    const { container, rerender } = render(
      <ProviderIcon icon="openai" name="OpenAI" className="a" />,
    );
    await waitFor(() => expect(container.querySelector("svg")).not.toBeNull());
    const svg = container.querySelector("svg");

    // A new className forces a re-render with the same icon.
    rerender(<ProviderIcon icon="openai" name="OpenAI" className="b" />);

    // A fresh { __html } object made React reset innerHTML on every commit,
    // replacing the <svg> node (costly with dozens of preset icons).
    expect(container.querySelector("svg")).toBe(svg);
  });

  it("shows initials at once for an unknown icon (nothing to load)", () => {
    const { container } = render(
      <ProviderIcon icon="no-such-icon" name="Acme Relay" />,
    );
    expect(container.textContent).toBe("AR");
  });
});

describe("lazy icon index (PERF-12)", () => {
  it("the eager name lists match the lazily loaded index", () => {
    expect([...INLINE_ICON_NAMES]).toEqual(Object.keys(icons).sort());
    expect([...URL_ICON_NAMES]).toEqual(Object.keys(iconUrls).sort());
  });

  it("iconNames.ts is up to date with the generator", () => {
    const source = fs.readFileSync("src/icons/extracted/index.ts", "utf8");
    expect(fs.readFileSync("src/icons/extracted/iconNames.ts", "utf8")).toBe(
      renderNames(readIconNames(source)),
    );
  });

  it("nothing outside the lazy loader imports the icon index eagerly", () => {
    const offenders: string[] = [];
    const walk = (dir: string) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const file = `${dir}/${entry.name}`;
        if (entry.isDirectory()) walk(file);
        else if (/\.(ts|tsx)$/.test(entry.name)) {
          const src = fs.readFileSync(file, "utf8");
          if (/from\s+["']@\/icons\/extracted["']/.test(src))
            offenders.push(file);
        }
      }
    };
    walk("src");
    expect(offenders).toEqual([]);
  });
});
