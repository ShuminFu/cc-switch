// Types for scripts/ci/upstream-drift.mjs (used by tests/scripts/upstreamDrift.test.ts).
export const DRIFT_BUDGET_COMMITS: number;
export interface DriftSummary {
  upstreamRef: string;
  baseRef: string;
  upstreamSha: string;
  baseSha: string;
  mergeBase: string;
  aheadCommits: number;
  conflicts: Array<{ file: string; hunks: number }>;
  upstreamSchemaVersion: number | null;
  baselineSchemaVersion: number | null;
  schemaAlert: boolean;
  watchedChanges: string[];
  presetChanges: string[];
  generatedAt: string;
}
export function parseSchemaVersion(
  source: string | null | undefined,
  name?: string,
): number | null;
export function parseMergeTree(stdout: string): {
  tree: string;
  files: string[];
  conflictMessages: string[];
};
export function countConflictHunks(text: string): number;
export function schemaAlert(
  upstreamVersion: number | null,
  baselineVersion: number | null,
): boolean;
export function issueTitle(summary: DriftSummary): string;
export function renderReport(summary: DriftSummary): string;
export function collectDrift(input: {
  cwd: string;
  upstreamRef: string;
  baseRef: string;
  now?: Date;
}): DriftSummary;
type SchemaAlertInput = Pick<
  DriftSummary,
  "upstreamSchemaVersion" | "baselineSchemaVersion" | "schemaAlert"
>;
export const SCHEMA_ALERT_MARKER_PREFIX: string;
export function schemaAlertMarker(summary: SchemaAlertInput): string;
export function schemaAlertComment(summary: SchemaAlertInput): string;
export function needsSchemaAlertComment(
  summary: SchemaAlertInput,
  commentBodies: string[],
): boolean;
