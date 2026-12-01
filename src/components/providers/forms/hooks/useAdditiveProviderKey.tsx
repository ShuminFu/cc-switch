import { useMemo, type ReactNode } from "react";
import {
  AdditiveProviderKeyField,
  additiveKeyMessagePrefix,
  type AdditiveKeyApp,
} from "../AdditiveProviderKeyField";
import type { AppSubmitChecks } from "../helpers/validateProviderSubmit";
import { resolveProviderKeyLock } from "./providerKeyLock";

interface UseAdditiveProviderKeyInput {
  app: AdditiveKeyApp;
  isEditMode: boolean;
  providerId?: string;
  value: string;
  onChange: (key: string) => void;
  /** Keys of the app's other providers in the database. */
  takenKeys: string[];
  /** Provider ids in the app's live config (and whether they are still loading). */
  liveIds: string[];
  liveIdsLoading: boolean;
}

/**
 * Provider-key input and its submit check for an additive app (OpenCode,
 * OpenClaw, Hermes): the key is the provider's id in the app's config, so it
 * must be unique and cannot be renamed once written to the live config.
 */
export function useAdditiveProviderKey({
  app,
  isEditMode,
  providerId,
  value,
  onChange,
  takenKeys,
  liveIds,
  liveIdsLoading,
}: UseAdditiveProviderKeyInput): {
  field: ReactNode;
  check: (modelCount?: number) => AppSubmitChecks["providerKey"];
} {
  const existingKeys = useMemo(
    () =>
      Array.from(
        new Set([...takenKeys, ...liveIds].filter((key) => key !== providerId)),
      ),
    [takenKeys, liveIds, providerId],
  );
  const lock = resolveProviderKeyLock({
    isEditMode,
    providerId,
    liveProviderIds: liveIds,
    liveIdsLoading,
  });

  return {
    field: (
      <AdditiveProviderKeyField
        app={app}
        value={value}
        onChange={onChange}
        existingKeys={existingKeys}
        locked={lock.locked}
        lockStateLoading={lock.loading}
      />
    ),
    check: (modelCount) => ({
      value,
      messagePrefix: additiveKeyMessagePrefix(app),
      lockStateLoading: lock.loading,
      locked: lock.locked,
      existingKeys,
      modelCount,
    }),
  };
}
