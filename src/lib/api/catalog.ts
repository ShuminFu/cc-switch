import { commands } from "@/types/generated/commands";
import type { CatalogInfo } from "@/types/generated/CatalogInfo";
export type { CatalogInfo };

export const catalogApi = {
  get: () => commands.getCatalog(),
  refresh: () => commands.refreshCatalog(),
};
