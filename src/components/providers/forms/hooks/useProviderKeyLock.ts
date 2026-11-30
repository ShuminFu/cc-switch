import { useMemo } from "react";
import type { AppId } from "@/lib/api";

/** Additive apps whose provider key becomes immutable once it exists in the live config. */
export interface ProviderKeyLockInput {
  appId: AppId;
  isEditMode: boolean;
  providerId?: string;
  /** OMO categories of OpenCode manage keys themselves and are never locked */
  isAnyOmoCategory: boolean;
  liveProviderIds: { opencode: string[]; openclaw: string[]; hermes: string[] };
  liveIdsLoading: { opencode: boolean; openclaw: boolean; hermes: boolean };
}

export interface ProviderKeyLock {
  /** The key exists in the app's live config, so renaming would orphan it */
  locked: boolean;
  /** Live ids are still loading; the key input stays disabled meanwhile */
  loading: boolean;
}

const lockedApp = (
  appId: AppId,
  isAnyOmoCategory: boolean,
): "opencode" | "openclaw" | "hermes" | null => {
  if (appId === "opencode") return isAnyOmoCategory ? null : "opencode";
  if (appId === "openclaw" || appId === "hermes") return appId;
  return null;
};

/** Pure form of the provider-key lock rules (REF-19). */
export function resolveProviderKeyLock(
  input: ProviderKeyLockInput,
): ProviderKeyLock {
  const app = lockedApp(input.appId, input.isAnyOmoCategory);
  if (!input.isEditMode || !app) return { locked: false, loading: false };
  return {
    loading: input.liveIdsLoading[app],
    locked: Boolean(
      input.providerId && input.liveProviderIds[app].includes(input.providerId),
    ),
  };
}

export function useProviderKeyLock(
  input: ProviderKeyLockInput,
): ProviderKeyLock {
  const {
    appId,
    isEditMode,
    providerId,
    isAnyOmoCategory,
    liveProviderIds,
    liveIdsLoading,
  } = input;
  return useMemo(
    () =>
      resolveProviderKeyLock({
        appId,
        isEditMode,
        providerId,
        isAnyOmoCategory,
        liveProviderIds,
        liveIdsLoading,
      }),
    [
      appId,
      isEditMode,
      providerId,
      isAnyOmoCategory,
      liveProviderIds,
      liveIdsLoading,
    ],
  );
}
