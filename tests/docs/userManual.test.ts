import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * DOC-03: every FEAT ticket of the previous roadmap has a user-facing page or
 * section, in English, Chinese and Japanese, and the links between the pages
 * resolve.
 */
const manual = path.resolve("docs/user-manual");
const LANGS = ["en", "zh", "ja"] as const;

function pages(lang: string, dir = "6-security"): string[] {
  return fs
    .readdirSync(path.join(manual, lang, dir))
    .filter((f) => f.endsWith(".md"))
    .sort();
}

describe("DOC-03: user manual", () => {
  const index = fs.readFileSync(path.join(manual, "README.md"), "utf8");

  it("maps every previous-roadmap FEAT ticket to an existing page", () => {
    for (let n = 1; n <= 10; n++) {
      const id = `FEAT-${String(n).padStart(2, "0")}`;
      const row = index.split("\n").find((l) => l.startsWith(`| ${id} `));
      expect(row, id).toBeTruthy();
      const link = row!.match(/\]\(\.\/(en\/[^)#]+)/)![1];
      for (const lang of LANGS) {
        const file = path.join(manual, link.replace(/^en\//, `${lang}/`));
        expect(fs.existsSync(file), `${id} → ${file}`).toBe(true);
      }
    }
  });

  it("has the same security pages in every language", () => {
    expect(pages("zh")).toEqual(pages("en"));
    expect(pages("ja")).toEqual(pages("en"));
    expect(pages("en").length).toBeGreaterThanOrEqual(8);
  });

  it("lists the new pages in each language's table of contents", () => {
    for (const lang of LANGS) {
      const readme = fs.readFileSync(path.join(manual, lang, "README.md"), "utf8");
      for (const page of pages(lang)) {
        expect(readme, `${lang}/README.md → ${page}`).toContain(`./6-security/${page}`);
      }
    }
  });

  it("relative links in the new pages resolve", () => {
    const broken: string[] = [];
    for (const lang of LANGS) {
      for (const page of pages(lang)) {
        const file = path.join(manual, lang, "6-security", page);
        const text = fs.readFileSync(file, "utf8");
        for (const m of text.matchAll(/\]\(((?!https?:|#)[^)#\s]+)(#[^)]*)?\)/g)) {
          const target = path.resolve(path.dirname(file), m[1]);
          if (!fs.existsSync(target)) broken.push(`${lang}/${page}: ${m[1]}`);
        }
      }
    }
    expect(broken).toEqual([]);
  });

  it("the changelog has an Unreleased section pointing at the pages", () => {
    const changelog = fs.readFileSync("CHANGELOG.md", "utf8");
    const unreleased = changelog.slice(
      changelog.indexOf("## [Unreleased]"),
      changelog.indexOf("## [3.17.0]"),
    );
    expect(unreleased).toContain("docs/user-manual/en/6-security/");
  });
});

/** FEAT-15: the privacy page lists every host the app itself contacts. */
describe("FEAT-15: privacy page", () => {
  const hosts = [
    "github.com",
    "models.dev",
    "raw.githubusercontent.com",
    "claude.ai",
    "opencode.ai",
    "registry.npmjs.org",
    "pypi.org",
    "api.github.com",
    "avatars.githubusercontent.com",
    "configUrl",
  ];
  it.each(LANGS)("%s lists every outbound host", (lang) => {
    const page = fs.readFileSync(
      path.join(manual, lang, "6-security", "6.9-privacy.md"),
      "utf8",
    );
    for (const host of hosts) expect(page).toContain(`\`${host}\``);
  });
});
