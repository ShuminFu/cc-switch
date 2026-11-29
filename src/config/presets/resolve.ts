/**
 * Vendor-based preset resolution (FE-02).
 *
 * Per-app preset files declare `PresetSpec`s: a `vendorId` plus the fields
 * that are specific to that app. `resolvePresets` merges each spec over its
 * vendor record from `vendors.ts`, so the exported preset arrays keep their
 * original runtime shape, plus a stable `id` (`"<vendorId>.<app>"`) and the
 * `vendorId` itself.
 *
 * A spec may override any vendor field. Setting a vendor field to `undefined`
 * removes it from the resolved preset (for apps where the vendor's default,
 * e.g. its `icon` or `endpointCandidates`, does not apply).
 */
import { deepClone } from "@/utils/deepClone";
import {
  getPresetVendor,
  type PresetVendorId,
  type PresetVendorInfo,
} from "./vendors";

/** Preset fields that live on the vendor record. */
export const VENDOR_FIELDS = [
  "name",
  "nameKey",
  "websiteUrl",
  "apiKeyUrl",
  "category",
  "isOfficial",
  "isPartner",
  "primePartner",
  "partnerPromotionKey",
  "icon",
  "iconColor",
  "endpointCandidates",
  "theme",
] as const;

export type VendorField = (typeof VENDOR_FIELDS)[number];

/** Identity fields every resolved preset carries. */
export interface PresetIdentity {
  /** Stable preset id, e.g. `"deepseek.claude"`. */
  id?: string;
  /** Key into the vendor registry (`vendors.ts`). */
  vendorId?: string;
}

/** Fields shared by every per-app preset type (vendor metadata + identity). */
export interface VendorPresetBase extends PresetVendorInfo, PresetIdentity {}

/** What a per-app preset file declares for one preset. */
export type PresetSpec<T> = Omit<T, VendorField | keyof PresetIdentity> &
  Partial<Pick<T, Extract<keyof T, VendorField>>> & {
    vendorId: PresetVendorId;
    /** Defaults to `"<vendorId>.<app>"`. */
    id?: string;
  };

/** Merge specs over their vendor records, preserving list order. */
export function resolvePresets<T extends PresetIdentity>(
  app: string,
  specs: ReadonlyArray<PresetSpec<T>>,
): T[] {
  return specs.map((spec) => {
    const { vendorId, id, ...appFields } = spec;
    const merged: Record<string, unknown> = {
      id: id ?? `${vendorId}.${app}`,
      vendorId,
      ...deepClone(getPresetVendor(vendorId)),
      ...appFields,
    };
    for (const field of VENDOR_FIELDS) {
      if (field in merged && merged[field] === undefined) delete merged[field];
    }
    return merged as unknown as T;
  });
}

/** `templateValues` for a preset that only asks for an API key. */
export function apiKeyTemplate(placeholder = "", label = "API Key") {
  return { apiKey: { label, placeholder, editorValue: "" } };
}

/** `templateValues` for an editable base URL (under `key`) plus API key. */
export function baseUrlTemplate(key: string, url: string, keyPlaceholder = "") {
  return {
    [key]: {
      label: "Base URL",
      placeholder: url,
      defaultValue: url,
      editorValue: "",
    },
    ...apiKeyTemplate(keyPlaceholder),
  };
}
