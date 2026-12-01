import type { Workflow } from "./workflows.mjs";

export interface InventoryItem {
  id: string;
  ticket: string;
  workflow: string;
  jobs: string[];
  legs?: string[];
  run: string;
  what: string;
}
export interface RequiredCheck {
  context: string;
  workflow: string;
  job: string;
}
export type Runs = Record<string, { url: string; date: string }>;
export declare const INVENTORY: InventoryItem[];
export declare const REQUIRED_CHECKS: RequiredCheck[];
export declare function checkInventory(
  workflows: Record<string, Workflow>,
  inventory?: InventoryItem[],
  required?: RequiredCheck[],
): string[];
export declare function mergeContexts(
  existing: string[],
  required?: RequiredCheck[],
): string[];
export declare function ledgerTable(
  runs?: Runs,
  inventory?: InventoryItem[],
): string;
export declare function readLedger(text: string): Runs;
export declare function writeLedger(
  text: string,
  runs: Runs,
  inventory?: InventoryItem[],
): string;
export declare function recordRun(
  text: string,
  id: string,
  url: string,
  date: string,
  inventory?: InventoryItem[],
): string;
