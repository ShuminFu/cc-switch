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
      // Startup also fetches the active locale and the English fallback.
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
      const en = localeBytes.get("en") ?? 0;
      const largestOther = Math.max(
        0,
        ...[...localeBytes].filter(([k]) => k !== "en").map(([, v]) => v),
      );
      const startupBytes = initialBytes + en + largestOther;

      this.emitFile({
        type: "asset",
        fileName: "bundle-report.json",
        source: JSON.stringify(
          { initialBytes, startupBytes, chunks: report },
          null,
          2,
        ),
      });
      this.info(
        `initial JS: ${(initialBytes / 1024 / 1024).toFixed(2)} MB in ${initial.size} chunk(s); ` +
          `with startup locales (en + largest other): ${(startupBytes / 1024 / 1024).toFixed(2)} MB`,
      );
    },
  };
}
