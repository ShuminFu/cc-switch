import type { SettingsFormState } from "@/hooks/useSettings";

/** Props every settings tab with form values receives (CCS-1209). */
export interface SettingsTabProps {
  settings: SettingsFormState;
  /** Saves at once; resolves false (and rolls back) when the save fails. */
  onAutoSave: (updates: Partial<SettingsFormState>) => Promise<boolean>;
}
