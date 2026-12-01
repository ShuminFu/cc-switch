export declare const REVIEW_LOCALES: string[];
export declare const COLUMNS: string[];
export declare const VERDICTS: string[];
export declare const DO_NOT_TRANSLATE: string[];

export type Flat = Map<string, unknown>;
export interface ReviewRecord {
  locale: string;
  reviews: {
    reviewer: string;
    date: string;
    accepted: number;
    corrected: number;
  }[];
  keys: Record<string, string>;
}
export interface SheetRow {
  key: string;
  english: string;
  translation: string;
  verdict: string;
  correction: string;
  comment: string;
  flags: string;
  context: string;
}
export interface Status {
  total: number;
  reviewed: number;
  changed: number;
  new: number;
}

export declare function flatten(
  obj: Record<string, unknown>,
  prefix?: string,
  out?: Flat,
): Flat;
export declare function setKey(
  obj: Record<string, unknown>,
  key: string,
  value: string,
): void;
export declare function fingerprint(
  english: string,
  translation: string,
): string;
export declare function placeholders(text: string): string[];
export declare function flagsFor(
  english: string,
  translation: string,
): string[];
export declare function findContexts(
  srcDir: string,
  root?: string,
): Map<string, string[]>;
export declare function emptyRecord(locale: string): ReviewRecord;
export declare function keyStates(
  enFlat: Flat,
  trFlat: Flat,
  record: ReviewRecord,
): Map<string, "reviewed" | "changed" | "new">;
export declare function reviewStatus(
  enFlat: Flat,
  trFlat: Flat,
  record: ReviewRecord,
): Status;
export declare function buildSheet(options: {
  enFlat: Flat;
  trFlat: Flat;
  record: ReviewRecord;
  contexts?: Map<string, string[]>;
  all?: boolean;
}): SheetRow[];
export declare function toCsv(
  rows: Partial<SheetRow>[] | Record<string, string>[],
  columns?: string[],
): string;
export declare function parseCsv(
  text: string,
  required?: string[],
): Record<string, string>[];
export declare function applySheet(options: {
  rows: Record<string, string>[];
  enFlat: Flat;
  localeObj: Record<string, unknown>;
  record: ReviewRecord;
  reviewer: string | undefined;
  date: string | undefined;
}): {
  locale: Record<string, unknown>;
  record: ReviewRecord;
  changes: { key: string; from: string; to: string }[];
  accepted: number;
  errors: string[];
};
export declare function statusTable(records: ReviewRecord[]): string;
export declare function liveTable(
  entries: { locale: string; status: Status }[],
): string;
export declare function writeStatusBlock(text: string, table: string): string;
export declare function readStatusBlock(text: string): string | null;
