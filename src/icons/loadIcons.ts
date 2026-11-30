/**
 * FE-03: the extracted SVG icon set (~170 kB) is loaded as its own chunk.
 * `preloadIcons()` starts the download at startup without blocking the
 * first paint; `useIconModule()` re-renders once it is available.
 */
import { useEffect, useState } from "react";

export type IconModule = typeof import("@/icons/extracted");

let cached: IconModule | null = null;
let pending: Promise<IconModule> | null = null;

export function preloadIcons(): Promise<IconModule> {
  if (cached) return Promise.resolve(cached);
  pending ??= import("@/icons/extracted").then((m) => {
    cached = m;
    return m;
  });
  return pending;
}

export function useIconModule(): IconModule | null {
  const [mod, setMod] = useState<IconModule | null>(cached);
  useEffect(() => {
    if (mod) return;
    let alive = true;
    void preloadIcons().then((m) => {
      if (alive) setMod(m);
    });
    return () => {
      alive = false;
    };
  }, [mod]);
  return mod;
}
