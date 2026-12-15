// Types for scripts/ci/filter-sarif.mjs (used by tests/scripts/filterSarif.test.ts).
export function isTestPath(relPath: string): boolean;
export function cfgTestRanges(source: string): Array<[number, number]>;
export function filterSarif<T extends { runs?: unknown[] }>(
  sarif: T,
  readSource: (relPath: string) => string | null,
): { sarif: T; dropped: number };
