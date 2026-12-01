export type Os = "macos" | "windows";
export declare const OSES: Record<Os, string>;
export declare const RESULTS: string[];
export declare const SEVERITIES: string[];
export declare const RESULT_COLUMNS: string[];

export interface ScriptCheck {
  id: string;
  task: string;
  expect: string;
  flow?: string;
}
export interface ScreenReaderScript {
  readers: Record<
    string,
    {
      name: string;
      start: string;
      next: string;
      activate: string;
      list: string;
    }
  >;
  standardChecks: ScriptCheck[];
  screens: {
    id: string;
    title: string;
    views: string[];
    setup?: string;
    standard?: boolean;
    notes?: string;
    checks?: ScriptCheck[];
  }[];
}
export interface ExpandedCheck {
  id: string;
  screen: string;
  flow: string | null;
  task: string;
  expect: string;
}
export interface Finding extends ExpandedCheck {
  severity: string;
  notes: string;
}
export interface Summary {
  total: number;
  pass: number;
  fail: number;
  na: number;
}

export declare function expandChecks(
  script: ScreenReaderScript,
  os: string,
): ExpandedCheck[];
export declare function renderChecklist(
  script: ScreenReaderScript,
  os: string,
): string;
export declare function resultsTemplate(
  script: ScreenReaderScript,
  os: string,
): string;
export declare function parseResults(text: string): Record<string, string>[];
export declare function evaluateResults(
  rows: Record<string, string>[],
  script: ScreenReaderScript,
  os: string,
): { errors: string[]; summary: Summary; findings: Finding[] };
export declare function issueDraft(
  finding: Finding,
  options: { os: Os; readerName: string; version: string; tester: string },
): { title: string; labels: string[]; body: string };
export declare function resultsRow(options: {
  os: Os;
  readerName: string;
  date: string;
  version: string;
  tester: string;
  summary: Summary;
  findings: Finding[];
  issueRefs?: string[];
}): string;
export declare function updateResultsTable(
  text: string,
  os: Os,
  row: string,
): string;
