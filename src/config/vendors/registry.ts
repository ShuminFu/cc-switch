/**
 * Vendor registry (REF-18): metadata shared by every app's preset for the same
 * vendor. The data lives in `registry.json` — plain JSON, the same shape the
 * signed remote preset feed (FEAT-05) uses for its `vendors` section.
 *
 * Only vendors whose metadata was identical across all preset files were moved here;
 * vendors with per-app differences keep their fields inline until the drift is resolved.
 */
import type { ProviderCategory } from "../../types";
import registry from "./registry.json";

export interface VendorMeta {
  websiteUrl: string;
  apiKeyUrl?: string;
  icon?: string;
  iconColor?: string;
  isPartner?: boolean;
  primePartner?: boolean;
  partnerPromotionKey?: string;
  category?: ProviderCategory;
  nameKey?: string;
}

export type VendorName = keyof typeof registry;

/** Field names a registry entry may carry (also the keys a feed may override). */
export const VENDOR_META_KEYS = [
  "websiteUrl",
  "apiKeyUrl",
  "icon",
  "iconColor",
  "isPartner",
  "primePartner",
  "partnerPromotionKey",
  "category",
  "nameKey",
] as const satisfies readonly (keyof VendorMeta)[];

export const VENDORS = registry as Record<VendorName, VendorMeta>;

/** Shared metadata for a vendor, spread into each app's preset entry. */
export const vendorMeta = (name: VendorName): VendorMeta => VENDORS[name];
