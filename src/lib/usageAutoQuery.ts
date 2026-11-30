import type { Provider } from "@/types";

/** FEAT-09: auto-query never runs more often than once a minute. */
export const MIN_AUTO_QUERY_INTERVAL_MINUTES = 1;
export const MAX_AUTO_QUERY_INTERVAL_MINUTES = 1440;

/**
 * Normalise an auto-query interval in minutes: 0 (or less) disables it, any
 * positive value is rounded down and kept within [1, 1440]. A positive value
 * below the minimum (e.g. 0.5) becomes the minimum instead of silently
 * turning auto-query off.
 */
export function clampAutoQueryInterval(minutes: number): number {
  if (!Number.isFinite(minutes) || minutes <= 0) return 0;
  return Math.min(
    MAX_AUTO_QUERY_INTERVAL_MINUTES,
    Math.max(MIN_AUTO_QUERY_INTERVAL_MINUTES, Math.floor(minutes)),
  );
}

/** Refetch interval in ms for an auto-query setting (false = disabled). */
export function autoQueryIntervalMs(
  minutes: number | undefined,
): number | false {
  const clamped = clampAutoQueryInterval(minutes ?? 0);
  return clamped > 0 ? clamped * 60 * 1000 : false;
}

/**
 * FEAT-09: how a provider's usage script may run. A script imported through
 * a deep link stays `untrusted` until the user opens and saves it in the
 * usage-script modal; until then it never runs on its own (no initial query,
 * no auto-refresh).
 */
export function usageScriptRunPolicy(
  provider: Provider,
  shouldAutoQuery: boolean,
): { untrusted: boolean; autoQueryInterval: number } {
  const script = provider.meta?.usage_script;
  const untrusted = script?.untrusted === true;
  return {
    untrusted,
    autoQueryInterval:
      shouldAutoQuery && !untrusted
        ? clampAutoQueryInterval(script?.autoQueryInterval || 0)
        : 0,
  };
}
