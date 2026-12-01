import type { FetchedModel } from "@/lib/api/model-fetch";
import { compareStrings, currentLocale } from "@/lib/locale";

/**
 * Fetched models grouped by vendor (`ownedBy`, "Other" when missing), the
 * vendors sorted in the UI language's collation (I18N-05) — shared by the
 * OpenClaw and Hermes model pickers.
 */
export function groupModelsByVendor(
  models: readonly FetchedModel[],
  locale: string = currentLocale(),
): [string, FetchedModel[]][] {
  const groups = new Map<string, FetchedModel[]>();
  for (const model of models) {
    const vendor = model.ownedBy || "Other";
    const list = groups.get(vendor);
    if (list) list.push(model);
    else groups.set(vendor, [model]);
  }
  return [...groups].sort(([a], [b]) => compareStrings(a, b, locale));
}
