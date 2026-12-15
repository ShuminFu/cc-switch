import { useCallback, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { useSaveSettingsMutation } from "@/lib/query";
import type { Settings } from "@/types";
import { sanitizeDir } from "./settingsDirectoryFields";
import {
  buildSettingsPayload,
  type SettingsFormState,
} from "./settingsPayload";
import { runSettingsSideEffects, type SaveScope } from "./settingsSideEffects";
import { queryKeys } from "@/lib/query/keys";

export interface SaveResult {
  requiresRestart: boolean;
}

export interface SaveSettingsRequest {
  scope: SaveScope;
  form: SettingsFormState | null;
  updates?: Partial<SettingsFormState>;
  /** Closure copy of the settings query, used when the cache is empty. */
  data?: Settings | null;
  /** Current and last-persisted app config dir override (full scope). */
  appConfigDir?: string;
  initialAppConfigDir?: string;
  silent?: boolean;
}

/**
 * The single settings save pipeline shared by autosave and explicit save:
 * build payload → persist → run the side-effect table for the scope.
 */
export function useSaveSettings() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const saveMutation = useSaveSettingsMutation();
  // F3-15 / CCS-061: saves run one at a time, in call order. A save fired
  // before React re-rendered carries a stale form; the updates of the saves
  // queued in the same burst are replayed on top of it so a later save
  // cannot revert an earlier one. The overlay is dropped once the queue
  // drains (every caller has a fresh form by then).
  const queueRef = useRef<Promise<unknown>>(Promise.resolve());
  const pendingRef = useRef(0);
  const overlayRef = useRef<Partial<SettingsFormState>>({});
  const lastPayloadRef = useRef<Settings | null>(null);

  const runSave = useCallback(
    async (
      request: SaveSettingsRequest,
      updates: Partial<SettingsFormState>,
    ): Promise<SaveResult | null> => {
      const { scope, data } = request;
      const form = request.form
        ? { ...request.form, ...overlayRef.current, ...updates }
        : null;
      if (!form) return null;

      try {
        // Capture the persisted state before mutating: the payload of the
        // previous save in this burst, else the live cache (the closure's
        // `data` can lag behind quick successive toggles).
        const prev =
          lastPayloadRef.current ??
          queryClient.getQueryData<Settings>(queryKeys.settings.all) ??
          data ??
          null;
        // Autosave keeps the persisted directory overrides: the Advanced
        // tab's inputs are drafts until saved explicitly.
        const payload = buildSettingsPayload(
          form,
          scope === "full" ? form : prev,
        );
        const appConfigDir = sanitizeDir(request.appConfigDir);

        await saveMutation.mutateAsync(payload);
        lastPayloadRef.current = payload;
        overlayRef.current = { ...overlayRef.current, ...updates };
        await runSettingsSideEffects({
          scope,
          next: payload,
          prev,
          updates,
          appConfigDir,
          t,
          queryClient,
          providersSynced: false,
        });

        if (scope === "auto") return { requiresRestart: false };

        const requiresRestart =
          appConfigDir !== (request.initialAppConfigDir ?? undefined);
        if (!request.silent) {
          toast.success(
            t("notifications.settingsSaved", {
              defaultValue: "Settings saved",
            }),
            { closeButton: true },
          );
        }
        return { requiresRestart };
      } catch (error) {
        console.error(
          scope === "auto"
            ? "[useSettings] Failed to auto-save settings"
            : "[useSettings] Failed to save settings",
          error,
        );
        toast.error(
          t("notifications.settingsSaveFailed", {
            defaultValue: "Failed to save settings: {{error}}",
            error: (error as Error)?.message ?? String(error),
          }),
        );
        throw error;
      }
    },
    [queryClient, saveMutation, t],
  );

  const save = useCallback(
    (request: SaveSettingsRequest): Promise<SaveResult | null> => {
      const updates = request.updates ?? {};
      pendingRef.current += 1;
      const run = queueRef.current
        .catch(() => undefined)
        .then(() => runSave(request, updates))
        .finally(() => {
          pendingRef.current -= 1;
          if (pendingRef.current === 0) {
            overlayRef.current = {};
            lastPayloadRef.current = null;
          }
        });
      queueRef.current = run;
      return run;
    },
    [runSave],
  );

  return { save, isSaving: saveMutation.isPending };
}
