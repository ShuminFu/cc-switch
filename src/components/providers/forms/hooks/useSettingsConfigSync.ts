import { useCallback, useEffect, useRef } from "react";
import { isPlainObject } from "@/lib/requestOverrides";

/**
 * Keeps a field hook's local state in step with settingsConfig edits made
 * elsewhere (the JSON editor, form.reset after a preset switch or a live
 * config load).
 *
 * The hook must report every string it writes through the returned
 * `markWritten`: those values are skipped once, so a field's own
 * write-and-normalize round trip (e.g. a base URL with its trailing slash
 * stripped in the JSON) never overwrites what the user is typing. Unparsable
 * or non-object JSON (a half-typed edit) is ignored.
 */
export function useSettingsConfigSync({
  enabled,
  settingsConfig,
  applyConfig,
}: {
  enabled: boolean;
  /** Current settingsConfig JSON; `undefined` disables syncing. */
  settingsConfig: string | undefined;
  /** Must be referentially stable. */
  applyConfig: (config: Record<string, unknown>) => void;
}): (written: string) => void {
  const lastWrittenRef = useRef<string | null>(null);

  useEffect(() => {
    if (!enabled || settingsConfig === undefined) return;

    const isOwnWrite = settingsConfig === lastWrittenRef.current;
    lastWrittenRef.current = null;
    if (isOwnWrite) return;

    let parsed: unknown;
    try {
      parsed = JSON.parse(settingsConfig);
    } catch {
      return;
    }
    if (!isPlainObject(parsed)) return;

    applyConfig(parsed);
  }, [enabled, settingsConfig, applyConfig]);

  return useCallback((written: string) => {
    lastWrittenRef.current = written;
  }, []);
}
