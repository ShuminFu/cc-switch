export type SubmitChannel = "homebrew" | "winget" | "scoop" | "aur" | "flatpak";
export declare const SUBMIT_CHANNELS: Record<
  SubmitChannel,
  { token: string; runner: string; repoVar?: string }
>;
export declare function flathubReadiness(options: {
  manifest: string;
  metainfo: string;
  minRuntime?: string | null;
}): string[];
export interface SubmitStep {
  cmd?: string[];
  cwd?: string;
  env?: Record<string, string>;
  copy?: [string, string];
}
export interface PlanItem {
  channel: SubmitChannel;
  action: "run" | "skip";
  reason: string;
  steps: SubmitStep[];
}
export declare function submissionPlan(options: {
  tag: string;
  manifests: string;
  env?: Record<string, string | undefined>;
  runner?: string;
  channels?: string[];
}): PlanItem[];
export declare function formatPlan(plan: PlanItem[]): string;
