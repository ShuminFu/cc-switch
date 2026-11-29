import { invoke } from "@/lib/tauri";

/** Signed remote preset & pricing catalog (FEAT-08). */
export interface CatalogInfo {
  source: "bundled" | "remote";
  version: number;
  generatedAt: string;
  /** app id -> preset objects (same shape as the bundled presets). */
  presets: Record<string, unknown[]>;
}

export const catalogApi = {
  get: () => invoke<CatalogInfo>("get_catalog"),
  refresh: () => invoke<CatalogInfo>("refresh_catalog"),
};
