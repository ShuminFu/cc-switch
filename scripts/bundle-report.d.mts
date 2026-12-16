export interface BundleAsset {
  file: string;
  type: "js" | "css";
  bytes: number;
  gzipBytes: number;
  entry: boolean;
  /** Names of ENTRY_FORBIDDEN entries found in an entry asset. */
  forbidden?: string[];
}

export interface Budgets {
  entryJsGzipKiB: number;
  totalJsGzipKiB: number;
  largestChunkGzipKiB: number;
}

export const ENTRY_BASELINE_GZIP_KIB: number;
export const ENTRY_TOLERANCE: number;
export const BUDGETS: Budgets;
export const ENTRY_FORBIDDEN: Array<{ name: string; marker: string }>;
export const LAZY_REQUIRED: Array<{ name: string; pattern: RegExp }>;

export function collect(distDir: string): BundleAsset[];
export function evaluate(
  assets: BundleAsset[],
  budgets?: Budgets,
): {
  totals: {
    entryJsGzip: number;
    totalJsGzip: number;
    largestChunkGzip: number;
  };
  failures: string[];
};
