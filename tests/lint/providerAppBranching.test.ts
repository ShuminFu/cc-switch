import fs from "node:fs";
import path from "node:path";
import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

/**
 * REF-10: the provider UI reads per-app facts from appCapabilities /
 * appTraits / the form adapters instead of comparing `appId` / `appType`
 * with app names. The ESLint rule enforces it in `pnpm lint`; this test
 * pins the rule's scope and the current state of the tree.
 */

const PROVIDERS_DIR = path.resolve("src/components/providers");
const ALLOWED_DIR = path.join(PROVIDERS_DIR, "forms", "adapters");
const COMPARISON =
  /\b(appId|appType)\s*[!=]==?\s*["'`]|["'`]\s*[!=]==?\s*(appId|appType)\b/;
/** "all" is a filter sentinel, not an app name. */
const ALL_SENTINEL = /[!=]==?\s*["'`]all["'`]|["'`]all["'`]\s*[!=]==?/;

/** REF-27: directories under the same rule as src/components/providers. */
const GUARDED_DIRS = ["src/components/proxy", "src/lib/query", "src/hooks"].map(
  (dir) => path.resolve(dir),
);

function comparisonsIn(files: string[], root: string): string[] {
  return files
    .flatMap((file) =>
      fs
        .readFileSync(file, "utf8")
        .split("\n")
        .map((line, i) => ({ file, line, n: i + 1 }))
        .filter(
          ({ line }) => COMPARISON.test(line) && !ALL_SENTINEL.test(line),
        ),
    )
    .map(({ file, n }) => `${path.relative(root, file)}:${n}`);
}

function sourceFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) return sourceFiles(full);
    return /\.(ts|tsx)$/.test(entry.name) ? [full] : [];
  });
}

describe("REF-10: no per-app branching in src/components/providers", () => {
  it("has no appId / appType comparisons outside forms/adapters", () => {
    const offenders = sourceFiles(PROVIDERS_DIR)
      .filter((file) => !file.startsWith(ALLOWED_DIR + path.sep))
      .flatMap((file) =>
        fs
          .readFileSync(file, "utf8")
          .split("\n")
          .map((line, i) => ({ file, line, n: i + 1 }))
          .filter(({ line }) => COMPARISON.test(line)),
      )
      .map(({ file, n }) => `${path.relative(PROVIDERS_DIR, file)}:${n}`);
    expect(offenders).toEqual([]);
  });

  it("the ESLint rule flags new comparisons and allow-lists the adapters", async () => {
    const eslint = new ESLint({ cwd: path.resolve(".") });
    const code = [
      "export const a = (appId: string) => appId === 'codex';",
      "export const b = (p: { appType: string }) => 'hermes' !== p.appType;",
      "",
    ].join("\n");
    const restricted = async (filePath: string) => {
      const [result] = await eslint.lintText(code, { filePath });
      return result.messages.filter(
        (m) =>
          m.ruleId === "no-restricted-syntax" &&
          /per-app trait/.test(m.message),
      ).length;
    };
    expect(
      await restricted("src/components/providers/ProviderEmptyState.tsx"),
    ).toBe(2);
    expect(
      await restricted("src/components/providers/forms/BasicFormFields.tsx"),
    ).toBe(2);
    expect(
      await restricted("src/components/providers/forms/adapters/appTraits.ts"),
    ).toBe(0);
  }, 60000);
});

describe("REF-27: the same guard for proxy UI, query layer and hooks", () => {
  it.each(GUARDED_DIRS.map((dir) => [path.relative(".", dir), dir]))(
    "%s has no appId / appType comparisons",
    (_name, dir) => {
      expect(comparisonsIn(sourceFiles(dir), dir)).toEqual([]);
    },
  );

  it("the ESLint rule covers the new directories", async () => {
    const eslint = new ESLint({ cwd: path.resolve(".") });
    const code = [
      "export const a = (appId: string) => appId === 'codex';",
      "export const b = (f: { appType?: string }) => f.appType === 'all';",
      "",
    ].join("\n");
    for (const filePath of [
      "src/components/proxy/ProxyToggle.tsx",
      "src/lib/query/failover.ts",
      "src/hooks/useProxyStatus.ts",
    ]) {
      const [result] = await eslint.lintText(code, { filePath });
      const hits = result.messages.filter(
        (m) =>
          m.ruleId === "no-restricted-syntax" &&
          /per-app trait/.test(m.message),
      );
      // the app name is flagged, the "all" sentinel is not
      expect(hits.map((m) => m.line)).toEqual([1]);
    }
  }, 60000);

  it("prompts refresh through react-query, not a window CustomEvent", () => {
    const offenders = sourceFiles(path.resolve("src")).filter((file) =>
      /prompt-imported|CustomEvent\(\s*["'`]prompt/.test(
        fs.readFileSync(file, "utf8"),
      ),
    );
    expect(offenders).toEqual([]);
  });
});
