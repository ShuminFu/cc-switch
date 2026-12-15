// Types for scripts/ci/check-release-channel.mjs (used by tests/scripts/releaseChannel.test.ts).
export const UPSTREAM_UPDATER_KEY_ID: string;
export function minisignKeyId(keyLine: string): string | null;
export function updaterKeyLine(pubkey: string | undefined): string;
export function catalogConfig(catalogRs: string): {
  url: string | null;
  keys: string[] | null;
};
export function checkReleaseChannel(input: {
  tauriConf: unknown;
  catalogRs: string;
  repository: string;
}): string[];
