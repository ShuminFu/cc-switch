// Types for scripts/ci/check-updater-endpoints.mjs (used by tests/scripts/releaseWorkflow.test.ts).
export function compareVersions(a: string, b: string): -1 | 0 | 1;
export function checkEndpoints(options: {
  endpoints: string[];
  tag: string;
  ownedPrefixes: string[];
  fetchVersion: (url: string) => Promise<string | null>;
  attempts?: number;
  delayMs?: number;
  sleep?: (ms: number) => Promise<void>;
}): Promise<{ ok: boolean; lines: string[] }>;
