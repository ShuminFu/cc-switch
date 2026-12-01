import { useCallback } from "react";
import { fmtUsd } from "./format";

/**
 * Formatter for USD amounts shown in the usage insights panels.
 * Stored values are always USD; this is display-only.
 */
export function useMoneyFormatter() {
  return useCallback(
    (usd: unknown, digits: number = 2) => fmtUsd(usd, digits),
    [],
  );
}
