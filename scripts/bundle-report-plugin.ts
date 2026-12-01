import type { Plugin } from "vite";

/**
 * Minimal bundle report (CCS-529): writes `bundle-report.json` next to the
 * build output with, per JS chunk, its size, whether it is loaded at startup
 * (entry + its static imports) and its largest modules. CI uploads it as an
 * artifact; `pnpm build:renderer` prints the initial-JS total.
 */
export function bundleReport(): Plugin {
  return {
    name: "cc-switch-bundle-report",
    apply: "build",
    generateBundle(_options, bundle) {
      const chunks = Object.values(bundle).filter(
        (c): c is Extract<typeof c, { type: "chunk" }> => c.type === "chunk",
      );
      const byName = new Map(chunks.map((c) => [c.fileName, c]));
      const initial = new Set<string>();
      const visit = (fileName: string) => {
        if (initial.has(fileName)) return;
        initial.add(fileName);
        byName.get(fileName)?.imports.forEach(visit);
      };
      chunks.filter((c) => c.isEntry).forEach((c) => visit(c.fileName));

      const report = chunks
        .map((c) => ({
          file: c.fileName,
          bytes: Buffer.byteLength(c.code, "utf8"),
          initial: initial.has(c.fileName),
          topModules: Object.entries(c.modules)
            .map(([id, m]) => ({
              id: id.replace(
                /^.*node_modules\/(\.pnpm\/[^/]+\/node_modules\/)?/,
                "",
              ),
              bytes: m.renderedLength,
            }))
            .sort((a, b) => b.bytes - a.bytes)
            .slice(0, 25),
        }))
        .sort((a, b) => b.bytes - a.bytes);
      const initialBytes = report
        .filter((c) => c.initial)
        .reduce((sum, c) => sum + c.bytes, 0);
      // Startup also fetches the active locale, and only that one: English
      // is not preloaded as a fallback (CCS-1101), so the worst case is the
      // largest single locale.
      const localeBytes = new Map(
        chunks
          .filter((c) =>
            /\/i18n\/locales\/[\w-]+\.json$/.test(c.facadeModuleId ?? ""),
          )
          .map((c) => [
            c.facadeModuleId!.replace(/^.*\/([\w-]+)\.json$/, "$1"),
            Buffer.byteLength(c.code, "utf8"),
          ]),
      );
      const [largestLocale, largestLocaleBytes] = [...localeBytes].reduce<
        [string | null, number]
      >((best, [k, v]) => (v > best[1] ? [k, v] : best), [null, 0]);
      const startupBytes = initialBytes + largestLocaleBytes;

      this.emitFile({
        type: "asset",
        fileName: "bundle-report.json",
        source: JSON.stringify(
          {
            initialBytes,
            startupBytes,
            largestLocale,
            largestLocaleBytes,
            chunks: report,
          },
          null,
          2,
        ),
      });
      this.info(
        `initial JS: ${(initialBytes / 1024 / 1024).toFixed(2)} MB in ${initial.size} chunk(s); ` +
          `with the largest locale (${largestLocale}): ${(startupBytes / 1024 / 1024).toFixed(2)} MB`,
      );
    },
  };
}
