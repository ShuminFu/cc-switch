import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  isGrokBuildConfigParseable,
  updateGrokBuildConfig,
  validateGrokBuildConfig,
  type GrokBuildConfigValues,
} from "@/utils/grokBuildConfig";

/** Structured edits are written into config.toml after this pause. */
export const GROK_RAW_SYNC_DEBOUNCE_MS = 150;

/**
 * The raw config.toml of the Grok Build form (CCS-1106). The structured
 * fields are the source of truth while they are edited: their values are
 * written into the TOML once typing pauses (one stringify instead of one
 * per keystroke), and `flush()` writes them at once, e.g. before submit.
 * Editing the raw text cancels a pending structured write. Validation is
 * memoized on the text.
 */
export function useGrokBuildRawConfig(
  initial: () => string,
  structured: () => GrokBuildConfigValues,
) {
  const [rawConfig, setRawConfigState] = useState(initial);
  const rawRef = useRef(rawConfig);
  const structuredRef = useRef(structured);
  structuredRef.current = structured;
  const pending = useRef<Partial<GrokBuildConfigValues> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const cancel = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    pending.current = null;
  }, []);

  const setRawConfig = useCallback(
    (value: string) => {
      cancel();
      rawRef.current = value;
      setRawConfigState(value);
    },
    [cancel],
  );

  /** Writes pending structured values now; returns the resulting text. */
  const flush = useCallback((): string => {
    const overrides = pending.current;
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    pending.current = null;
    if (!overrides) return rawRef.current;
    const current = rawRef.current;
    // An unparseable raw config is never rewritten (CCS-1029).
    if (!isGrokBuildConfigParseable(current)) return current;
    const next = updateGrokBuildConfig(current, {
      ...structuredRef.current(),
      ...overrides,
    });
    rawRef.current = next;
    setRawConfigState(next);
    return next;
  }, []);

  /** Records a structured edit; the TOML follows after the debounce. */
  const syncStructured = useCallback(
    (overrides: Partial<GrokBuildConfigValues>) => {
      pending.current = { ...pending.current, ...overrides };
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(flush, GROK_RAW_SYNC_DEBOUNCE_MS);
    },
    [flush],
  );

  useEffect(() => cancel, [cancel]);

  const rawConfigError = useMemo(
    () => validateGrokBuildConfig(rawConfig),
    [rawConfig],
  );
  const structuredLocked = useMemo(
    () => !isGrokBuildConfigParseable(rawConfig),
    [rawConfig],
  );

  return {
    rawConfig,
    setRawConfig,
    syncStructured,
    flush,
    rawConfigError,
    structuredLocked,
  };
}
