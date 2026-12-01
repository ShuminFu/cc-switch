export declare const INLINE_LIMIT: number;
export declare function pickInput(names: string[]): string | null;
export declare function issueTitle(target: string): string;
export declare function crashIssueBody(options: {
  target: string;
  files: { name: string; bytes: Buffer }[];
  runUrl: string;
  sha: string;
}): string;
export declare function readArtifacts(
  dir: string,
): { name: string; bytes: Buffer }[];
