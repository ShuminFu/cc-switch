import type { ProviderCategory, ProviderMeta } from "@/types";

/** `initialData` of ProviderForm (edit mode). */
export type ProviderFormInitialData =
  | {
      name?: string;
      websiteUrl?: string;
      notes?: string;
      settingsConfig?: Record<string, unknown>;
      category?: ProviderCategory;
      meta?: ProviderMeta;
      icon?: string;
      iconColor?: string;
    }
  | undefined;
