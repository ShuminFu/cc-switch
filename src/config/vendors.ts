import type { ProviderCategory } from "@/types";

/**
 * Vendor metadata shared by every app's preset catalog. A vendor's links,
 * category, partner flags and icon are declared here once; catalogs spread
 * `vendorFields(id)` into their preset and add only app-specific config.
 *
 * Vendors are migrated here one at a time (CCS-199); presets of vendors not
 * listed yet still declare these fields inline.
 */
export interface VendorMeta {
  websiteUrl: string;
  apiKeyUrl?: string;
  category: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  icon?: string;
  iconColor?: string;
}

const SHENGSUANYUN_REFERRAL_URL =
  "https://www.shengsuanyun.com/?from=CH_4HHXMRYF";
const KIMI_CODE_URL = "https://www.kimi.com/code/?aff=cc-switch";

export const VENDORS = {
  shengsuanyun: {
    websiteUrl: SHENGSUANYUN_REFERRAL_URL,
    apiKeyUrl: SHENGSUANYUN_REFERRAL_URL,
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "shengsuanyun",
    icon: "shengsuanyun",
  },
  "kimi-for-coding": {
    websiteUrl: KIMI_CODE_URL,
    apiKeyUrl: KIMI_CODE_URL,
    category: "cn_official",
    icon: "kimi",
    iconColor: "#6366F1",
  },
} as const satisfies Record<string, VendorMeta>;

export type VendorId = keyof typeof VENDORS;

/** The vendor's shared preset fields, to spread into an app preset. */
export const vendorFields = <Id extends VendorId>(
  id: Id,
): (typeof VENDORS)[Id] => VENDORS[id];
