import { useCallback, useEffect, useRef, useState } from "react";
import type { FieldValues, UseFormReturn } from "react-hook-form";

/**
 * UX-02: report whether the user has changed a form, for the unsaved-changes
 * guard of `FullScreenPanel`.
 *
 * Forms here normalise values programmatically (adapters call `setValue` on
 * mount, async loads fill fields), so react-hook-form's `isDirty` against
 * `defaultValues` gives false positives and misses `setValue` edits. Instead
 * the baseline is snapshotted at the user's first pointer/key interaction
 * with the form (capture phase, i.e. before that interaction changes
 * anything), and the form is dirty while its values differ from it.
 *
 * Spread the returned props on the form's root element.
 */
export function useFormDirtyTracker<T>({
  getValues,
  subscribe,
  onDirtyChange,
}: {
  /** Current form values (must be JSON-serialisable). */
  getValues: () => T;
  /** Subscribe to value changes; returns an unsubscribe function. */
  subscribe: (listener: () => void) => () => void;
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const baselineRef = useRef<string | null>(null);
  const dirtyRef = useRef(false);
  const getValuesRef = useRef(getValues);
  getValuesRef.current = getValues;
  const onDirtyChangeRef = useRef(onDirtyChange);
  onDirtyChangeRef.current = onDirtyChange;

  const check = useCallback(() => {
    if (baselineRef.current === null) return;
    const dirty = serialize(getValuesRef.current()) !== baselineRef.current;
    if (dirty !== dirtyRef.current) {
      dirtyRef.current = dirty;
      onDirtyChangeRef.current?.(dirty);
    }
  }, []);

  useEffect(() => subscribe(check), [subscribe, check]);

  useEffect(
    () => () => {
      if (dirtyRef.current) onDirtyChangeRef.current?.(false);
    },
    [],
  );

  const markBaseline = useCallback(() => {
    if (baselineRef.current === null) {
      baselineRef.current = serialize(getValuesRef.current());
    }
  }, []);

  return {
    onPointerDownCapture: markBaseline,
    onKeyDownCapture: markBaseline,
  };
}

function serialize(value: unknown): string {
  try {
    return JSON.stringify(value) ?? "";
  } catch {
    // unserialisable values never compare equal: treat as dirty
    return `unserializable:${Math.random()}`;
  }
}

/**
 * `useFormDirtyTracker` for a react-hook-form instance. `extra` is form state
 * kept outside react-hook-form (plain `useState` fields); it takes part in
 * the comparison and is re-checked whenever it changes.
 */
export function useRhfDirtyTracker<T extends FieldValues>(
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  form: UseFormReturn<T, any, any>,
  onDirtyChange?: (dirty: boolean) => void,
  extra?: unknown,
) {
  const extraRef = useRef(extra);
  extraRef.current = extra;
  const listenerRef = useRef<(() => void) | null>(null);
  const subscribe = useCallback(
    (listener: () => void) => {
      listenerRef.current = listener;
      const sub = form.watch(() => listener());
      return () => {
        listenerRef.current = null;
        sub.unsubscribe();
      };
    },
    [form],
  );
  const getValues = useCallback(
    () => ({ values: form.getValues(), extra: extraRef.current }),
    [form],
  );
  const props = useFormDirtyTracker({ getValues, subscribe, onDirtyChange });
  const extraKey = serialize(extra);
  useEffect(() => {
    listenerRef.current?.();
  }, [extraKey]);
  return props;
}

/**
 * `useFormDirtyTracker` for forms kept in plain `useState`: pass every edited
 * value; the result is dirty once they differ from their state at the user's
 * first interaction. Spread `trackerProps` on the element wrapping the fields.
 * Pass `active = false` while the form is closed so a reopened form starts
 * clean.
 */
export function useValuesDirtyTracker(values: unknown, active = true) {
  const key = serialize(values);
  const keyRef = useRef(key);
  keyRef.current = key;
  const [baseline, setBaseline] = useState<string | null>(null);
  useEffect(() => {
    if (!active) setBaseline(null);
  }, [active]);
  const markBaseline = useCallback(() => {
    const snapshot = keyRef.current;
    setBaseline((current) => current ?? snapshot);
  }, []);
  return {
    isDirty: baseline !== null && key !== baseline,
    trackerProps: {
      onPointerDownCapture: markBaseline,
      onKeyDownCapture: markBaseline,
    },
  };
}
