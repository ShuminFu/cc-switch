export interface PriceRow {
  model_id: string;
  display_name?: string;
  input: string;
  output: string;
  cache_read?: string;
  cache_creation?: string;
  source?: string;
}

export interface PriceChange {
  field: string;
  label: string;
  old: string;
  new: string;
}

export interface PriceDiff {
  model_id: string;
  display_name: string;
  source: string;
  changes: PriceChange[];
}

export const PRICE_FIELDS: [string, string][];
export function modelsDevRows(data: unknown): PriceRow[];
export function diffPrices(
  builtin: PriceRow[],
  upstream: PriceRow[],
): PriceDiff[];
export function renderDiffMarkdown(diffs: PriceDiff[]): string;
