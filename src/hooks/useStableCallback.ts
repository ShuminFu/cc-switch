import { useCallback, useLayoutEffect, useRef } from "react";

/** A callback with a stable identity that always calls the latest `fn`. */
export function useStableCallback<A extends unknown[], R>(
  fn: (...args: A) => R,
): (...args: A) => R {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: A) => ref.current(...args), []);
}

/** `useStableCallback` that stays undefined while `fn` is undefined. */
export function useOptionalStableCallback<A extends unknown[], R>(
  fn: ((...args: A) => R) | undefined,
): ((...args: A) => R) | undefined {
  const stable = useStableCallback((...args: A) => fn?.(...args) as R);
  return fn ? stable : undefined;
}
