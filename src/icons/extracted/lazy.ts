// PERF-12: the icon index (inline SVG strings + asset URLs, ~135 KB) is a
// separate chunk loaded on first use; only the names (and ./metadata) are
// part of the initial bundle.
import { INLINE_ICON_NAMES, URL_ICON_NAMES } from "./iconNames";

type IconIndex = typeof import("./index");

const inlineNames = new Set(INLINE_ICON_NAMES);
const urlNames = new Set(URL_ICON_NAMES);

/** All icon names, sorted (for the icon picker). */
export const iconList: readonly string[] = [
  ...INLINE_ICON_NAMES,
  ...URL_ICON_NAMES,
].sort();

export function hasIcon(name: string): boolean {
  const key = name.toLowerCase();
  return inlineNames.has(key) || urlNames.has(key);
}

export function isUrlIcon(name: string): boolean {
  return urlNames.has(name.toLowerCase());
}

let loaded: IconIndex | null = null;
let pending: Promise<IconIndex> | null = null;

/** The icon index if it has already been loaded (synchronous fast path). */
export function getLoadedIconIndex(): IconIndex | null {
  return loaded;
}

/** Load the icon index once; later calls share the same promise. */
export function loadIconIndex(): Promise<IconIndex> {
  pending ??= import("./index").then((mod) => {
    loaded = mod;
    return mod;
  });
  return pending;
}
