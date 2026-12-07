import { useCallback, useEffect, useLayoutEffect, useRef } from "react";

export interface FormDirtyReporter {
  /**
   * Attach to the form's `onPointerDownCapture` / `onKeyDownCapture`. The
   * first interaction captures the snapshot of the last render (i.e. before
   * the interaction's own change) as the clean baseline.
   */
  onInteractCapture: () => void;
  /** Forget the baseline: the form is clean until the next interaction. */
  resetBaseline: () => void;
}

/**
 * Reports whether a form differs from its state at the user's first
 * interaction, for an unsaved-changes guard.
 *
 * `snapshot` is a stable serialization of everything the user can edit. No
 * baseline exists before the first interaction, so changes made by init
 * effects (live config, common-config merges, async loads) never count as
 * edits. After it, `onDirtyChange` is called only when the dirty state
 * changes (reverting an edit reports clean), and `false` on unmount.
 *
 * Known trade-off: async init that completes *after* the first interaction
 * (e.g. a slow snippet load) is counted as a change and can cause one extra
 * "discard changes?" prompt. A false prompt is acceptable; losing edits is
 * not.
 */
export function useFormDirtyReporter(
  snapshot: string,
  onDirtyChange?: (dirty: boolean) => void,
): FormDirtyReporter {
  // Snapshot of the last committed render (read by the capture handler).
  const renderedSnapshotRef = useRef(snapshot);
  const baselineRef = useRef<string | null>(null);
  const reportedDirtyRef = useRef(false);
  const onDirtyChangeRef = useRef(onDirtyChange);

  useLayoutEffect(() => {
    onDirtyChangeRef.current = onDirtyChange;
  });

  const report = useCallback((dirty: boolean) => {
    if (reportedDirtyRef.current === dirty) return;
    reportedDirtyRef.current = dirty;
    onDirtyChangeRef.current?.(dirty);
  }, []);

  useEffect(() => {
    renderedSnapshotRef.current = snapshot;
    const baseline = baselineRef.current;
    report(baseline !== null && snapshot !== baseline);
  }, [snapshot, report]);

  useEffect(
    () => () => {
      reportedDirtyRef.current = false;
      onDirtyChangeRef.current?.(false);
    },
    [],
  );

  const onInteractCapture = useCallback(() => {
    if (baselineRef.current === null) {
      baselineRef.current = renderedSnapshotRef.current;
    }
  }, []);

  const resetBaseline = useCallback(() => {
    baselineRef.current = null;
    report(false);
  }, [report]);

  return { onInteractCapture, resetBaseline };
}
