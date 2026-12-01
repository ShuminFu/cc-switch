export type Kind = "updater" | "gpg" | "authenticode" | "macos-cli";
export declare const KINDS: Kind[];
export declare const RELEASE_KEY_ASSET: string;
export declare function isUpdaterArtifact(name: string): boolean;
export declare function isLinuxAsset(name: string): boolean;
export declare function isWindowsSigned(name: string): boolean;
export declare function isMacCli(name: string): boolean;
export declare function peHasSignature(buf: Buffer): boolean;
export declare function msiHasSignature(buf: Buffer): boolean;
export declare function machoSignature(buf: Buffer): {
  slices: number;
  signed: boolean;
};
export declare function normFpr(fpr: string | null | undefined): string;
export interface CheckResult {
  kind: Kind;
  asset: string;
  ok: boolean;
  detail: string;
}
export interface Report {
  ok: boolean;
  results: CheckResult[];
  skipped: string[];
}
export declare function verifyRelease(options: {
  dir: string;
  updaterPubkey?: string;
  pinnedFingerprint?: string | null;
  require?: string[];
}): Report;
export declare function formatReport(report: Report, title?: string): string;
