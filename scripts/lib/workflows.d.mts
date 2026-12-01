export interface Job {
  id: string;
  name: string;
  needs: string[];
  if: string | null;
  runsOn?: string;
  matrixOs: string[];
}
export interface Workflow {
  file: string;
  name: string;
  triggers: string[];
  pullRequestPaths: boolean;
  jobs: Record<string, Job>;
}
export declare function parseWorkflow(text: string, file?: string): Workflow;
export declare function readWorkflows(dir: string): Record<string, Workflow>;
