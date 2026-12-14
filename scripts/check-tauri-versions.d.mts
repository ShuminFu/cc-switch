export const TAURI_PAIRS: Record<string, string>;
export const MIN_CLI_VERSION: string;
export function pnpmLockedVersions(pnpmLock: string): Record<string, string>;
export function cargoLockedVersions(cargoLock: string): Record<string, string>;
export function checkTauriVersions(input: {
  pnpmLock: string;
  cargoLock: string;
}): string[];
