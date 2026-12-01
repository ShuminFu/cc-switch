import { useRef, type MutableRefObject } from "react";

/**
 * A ref that always holds the value from the latest render.
 *
 * Use it when a long-lived object (an editor instance, a subscription) created
 * in a mount-only effect needs to read the current prop without the effect
 * re-running when that prop changes. Reading `ref.current` inside the effect
 * or a callback is exhaustive-deps clean and never sees a stale value.
 */
export function useLatestRef<T>(value: T): MutableRefObject<T> {
  const ref = useRef(value);
  // Updated during render (same pattern as useTauriEvent / useLastValidValue)
  // so effects declared in the same component already see the new value.
  ref.current = value;
  return ref;
}
