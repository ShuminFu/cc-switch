import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const manual = path.resolve(__dirname, "../../docs/user-manual");
const chapter = (lang: string) =>
  fs.readdirSync(path.join(manual, lang, "1-getting-started")).sort();

describe("UX-14: translated getting-started manual", () => {
  it.each(["fr", "es", "ko", "pt-BR"])(
    "%s has every getting-started page and is linked from the index",
    (lang) => {
      expect(chapter(lang)).toEqual(chapter("en"));
      const index = fs.readFileSync(path.join(manual, "README.md"), "utf8");
      expect(index).toContain(`./${lang}/README.md`);
      for (const page of chapter(lang)) {
        const text = fs.readFileSync(
          path.join(manual, lang, "1-getting-started", page),
          "utf8",
        );
        // Relative links must resolve (chapters 2-6 point at the English manual).
        for (const [, target] of text.matchAll(/\]\((\.[^)#]+)/g)) {
          const resolved = path.resolve(
            path.join(manual, lang, "1-getting-started"),
            target,
          );
          expect(fs.existsSync(resolved), `${lang}/${page} → ${target}`).toBe(
            true,
          );
        }
      }
    },
  );
});
