import { useEffect, useSyncExternalStore } from "react";

/**
 * The extracted icon set (~135 KB of inline SVG) is loaded on first use
 * instead of being part of the startup chunk (CCS-529).
 */
type IconModule = typeof import("./extracted");

let iconModule: IconModule | null = null;
let loading: Promise<IconModule> | null = null;
const listeners = new Set<() => void>();

export function loadIcons(): Promise<IconModule> {
  if (!loading) {
    loading = import("./extracted").then((mod) => {
      iconModule = mod;
      listeners.forEach((listener) => listener());
      return mod;
    });
  }
  return loading;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** The icon module once loaded (`null` while loading); triggers the load. */
export function useIconModule(enabled = true): IconModule | null {
  const mod = useSyncExternalStore(
    subscribe,
    () => iconModule,
    () => iconModule,
  );
  useEffect(() => {
    if (enabled && !mod) void loadIcons();
  }, [enabled, mod]);
  return mod;
}
