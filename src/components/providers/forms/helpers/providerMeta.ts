import type { ProviderMeta } from "@/types";

export interface PresetPartnerInfo {
  isPartner?: boolean;
  partnerPromotionKey?: string;
}

/**
 * Copies a preset's partner flags into provider meta so they survive the
 * save (the backend reads `partnerPromotionKey`, e.g. "google-official" for
 * Gemini OAuth detection; the provider card reads `isPartner`).
 *
 * Returns `meta` itself when the preset carries neither flag, and never
 * writes `isPartner: false`.
 */
export function applyPresetPartnerMeta(
  meta: ProviderMeta | undefined,
  preset: PresetPartnerInfo | null | undefined,
): ProviderMeta | undefined {
  if (!preset?.isPartner && !preset?.partnerPromotionKey) {
    return meta;
  }

  return {
    ...(meta ?? {}),
    ...(preset.isPartner ? { isPartner: true } : {}),
    ...(preset.partnerPromotionKey
      ? { partnerPromotionKey: preset.partnerPromotionKey }
      : {}),
  };
}
