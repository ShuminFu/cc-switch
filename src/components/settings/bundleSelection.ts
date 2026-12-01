/** Selection helpers shared by team-bundle export and import (CCS-723). */
import type { BundleSelection, EntityRef } from "@/lib/api/teamBundles";

export const refKey = (ref: EntityRef) => `${ref.app}/${ref.id}`;

export const EMPTY_BUNDLE_SELECTION: BundleSelection = {
  providers: [],
  mcpServers: [],
  prompts: [],
  routing: [],
};

/** Adds (`on`) or removes `item`; `same` identifies the existing entry. */
export function toggleItem<T>(
  list: T[],
  item: T,
  on: boolean,
  same: (a: T) => boolean,
): T[] {
  return on
    ? [...list.filter((x) => !same(x)), item]
    : list.filter((x) => !same(x));
}

export const hasRef = (list: EntityRef[], ref: EntityRef) =>
  list.some((r) => refKey(r) === refKey(ref));

export const toggleRef = (list: EntityRef[], ref: EntityRef, on: boolean) =>
  toggleItem(list, ref, on, (r) => refKey(r) === refKey(ref));

export const toggleId = <T extends string>(list: T[], id: T, on: boolean) =>
  toggleItem(list, id, on, (x) => x === id);

export const selectionCount = (selection: BundleSelection) =>
  selection.providers.length +
  selection.mcpServers.length +
  selection.prompts.length +
  selection.routing.length;

export function encodeBase64Utf8(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  bytes.forEach((b) => (binary += String.fromCharCode(b)));
  return btoa(binary);
}
