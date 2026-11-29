import type { ProviderCategory } from "@/types";
import type { PresetTheme } from "../claudeProviderPresets";

/**
 * Vendor metadata shared by every app's preset for the same vendor
 * (CCS-212). App-specific fields (endpoints, models, settingsConfig,
 * theme, ...) stay in the per-app preset files.
 */
export interface VendorMeta {
  /** Display name (also the preset name in every app). */
  name: string;
  /** i18n key for a localized display name. */
  nameKey?: string;
  websiteUrl: string;
  /**
   * Root (Anthropic-compatible) API base URL. The app templates default
   * their base URL to it, and OpenAI-compatible endpoints to `${baseUrl}/v1`.
   * Never copied onto a preset as is.
   */
  baseUrl?: string;
  /** Sign-up / API key page, often carrying the partner referral code. */
  apiKeyUrl?: string;
  category?: ProviderCategory;
  isOfficial?: boolean;
  /** Commercial partner. */
  isPartner?: boolean;
  /** Top-tier partner (heart badge). */
  primePartner?: boolean;
  /** i18n key under providerForm.partnerPromotion.* */
  partnerPromotionKey?: string;
  icon?: string;
  iconColor?: string;
  /** Request URL candidates (only when identical in every app). */
  endpointCandidates?: string[];
  /** Visual theme (only when identical in every app). */
  theme?: PresetTheme;
}
