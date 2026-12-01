/** The current additive app's provider key becomes immutable once it exists in the live config. */
export interface ProviderKeyLockInput {
  isEditMode: boolean;
  providerId?: string;
  /** Provider ids present in the app's live config. */
  liveProviderIds: string[];
  liveIdsLoading: boolean;
}

export interface ProviderKeyLock {
  /** The key exists in the app's live config, so renaming would orphan it */
  locked: boolean;
  /** Live ids are still loading; the key input stays disabled meanwhile */
  loading: boolean;
}

/** Pure form of the provider-key lock rules (REF-19). */
export function resolveProviderKeyLock(
  input: ProviderKeyLockInput,
): ProviderKeyLock {
  if (!input.isEditMode) return { locked: false, loading: false };
  return {
    loading: input.liveIdsLoading,
    locked: Boolean(
      input.providerId && input.liveProviderIds.includes(input.providerId),
    ),
  };
}
