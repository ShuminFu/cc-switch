import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  codexTomlApi,
  type CodexTomlEdit,
  type CodexTomlFields,
} from "@/lib/api/codexToml";

/**
 * REF-17: React access to the backend Codex `config.toml` reader/editor
 * (`toml_edit`, format preserving). Replaces the frontend regex line
 * editors.
 *
 * - `useCodexTomlFields` reads the form fields of a text, debounced, and
 *   only ever reports the result for the latest text.
 * - `useCodexTomlEditor` applies field edits through a serial queue: one
 *   request in flight, later edits to the same field coalesce, a result is
 *   only written if the text did not change meanwhile (otherwise the edits
 *   are re-applied to the new text), and edits to invalid TOML wait until
 *   the user's text parses again — the text itself is never replaced.
 */

const errorMessage = (error: unknown): string =>
  error instanceof Error ? error.message : String(error);

// Read results are a pure function of the text: cache the recent ones so a
// list of provider cards does not re-parse on every render.
const INSPECT_CACHE_LIMIT = 200;
const inspectCache = new Map<string, Promise<CodexTomlFields>>();

/** Read the form fields of `text` (cached). Rejects on invalid TOML. */
export function inspectCodexToml(text: string): Promise<CodexTomlFields> {
  const cached = inspectCache.get(text);
  if (cached) return cached;
  const pending = codexTomlApi.inspect(text);
  inspectCache.set(text, pending);
  // Errors are not cached; a transient IPC failure must be retryable.
  pending.catch(() => inspectCache.delete(text));
  if (inspectCache.size > INSPECT_CACHE_LIMIT) {
    const oldest = inspectCache.keys().next().value;
    if (oldest !== undefined) inspectCache.delete(oldest);
  }
  return pending;
}

/** Test hook: forget cached reads. */
export function clearCodexTomlCache(): void {
  inspectCache.clear();
}

export interface CodexTomlFieldsState {
  /** Fields of the last text that parsed (kept while the text is invalid). */
  fields: CodexTomlFields | undefined;
  /** The text `fields` were read from. */
  fieldsText: string | undefined;
  /** Parse error of the current text, if any. */
  error: string | null;
}

const EMPTY_STATE: CodexTomlFieldsState = {
  fields: undefined,
  fieldsText: undefined,
  error: null,
};

/**
 * Fields of `text`, read by the backend. `undefined`/`null` text reads
 * nothing. A slow answer for an older text never overwrites a newer one.
 */
export function useCodexTomlFields(
  text: string | undefined | null,
  { debounceMs = 0 }: { debounceMs?: number } = {},
): CodexTomlFieldsState {
  const [state, setState] = useState<CodexTomlFieldsState>(EMPTY_STATE);

  useEffect(() => {
    if (typeof text !== "string") {
      setState(EMPTY_STATE);
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      inspectCodexToml(text).then(
        (fields) => {
          if (!cancelled) setState({ fields, fieldsText: text, error: null });
        },
        (error: unknown) => {
          if (!cancelled)
            setState((prev) => ({ ...prev, error: errorMessage(error) }));
        },
      );
    }, debounceMs);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [text, debounceMs]);

  return state;
}

/** Edits to the same field replace each other in the queue. */
const editKey = (edit: CodexTomlEdit): string =>
  "field" in edit ? `${edit.op}:${edit.field}` : edit.op;

/** Put a batch back in front of the queue; newer edits for a field win. */
const requeue = (
  pending: { current: Map<string, CodexTomlEdit> },
  batch: Map<string, CodexTomlEdit>,
) => {
  pending.current = new Map([...batch, ...pending.current]);
};

export interface CodexTomlEditor {
  /** Queue `edits`; they are applied to the latest text, in order. */
  apply: (edits: CodexTomlEdit[]) => void;
  /** Drop queued and in-flight edits (e.g. the text was replaced by a preset). */
  cancel: () => void;
  /** Whether edits are queued or in flight. */
  isBusy: () => boolean;
  /** Resolves with the text once no edit is queued (or the rest wait on a parse error). */
  whenIdle: () => Promise<string>;
  /** Parse error that is holding back queued edits. */
  blockedError: string | null;
}

/**
 * Serial, coalescing editor for a Codex `config.toml` text owned by the
 * caller (`text` / `onChange`).
 */
export function useCodexTomlEditor(
  text: string,
  onChange: (next: string) => void,
): CodexTomlEditor {
  const textRef = useRef(text);
  const onChangeRef = useRef(onChange);
  const pendingRef = useRef(new Map<string, CodexTomlEdit>());
  const runningRef = useRef(false);
  // Text that failed to parse; queued edits wait until the text changes.
  const blockedOnRef = useRef<string | null>(null);
  const generationRef = useRef(0);
  const idleWaitersRef = useRef<Array<(text: string) => void>>([]);
  const mountedRef = useRef(true);
  const [blockedError, setBlockedError] = useState<string | null>(null);

  useLayoutEffect(() => {
    textRef.current = text;
  }, [text]);
  useLayoutEffect(() => {
    onChangeRef.current = onChange;
  }, [onChange]);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const settleIdle = useCallback(() => {
    if (runningRef.current) return;
    if (
      pendingRef.current.size > 0 &&
      blockedOnRef.current !== textRef.current
    ) {
      return;
    }
    const waiters = idleWaitersRef.current;
    idleWaitersRef.current = [];
    waiters.forEach((resolve) => resolve(textRef.current));
  }, []);

  const flush = useCallback(async () => {
    if (runningRef.current) return;
    runningRef.current = true;
    const generation = generationRef.current;
    try {
      while (
        pendingRef.current.size > 0 &&
        blockedOnRef.current !== textRef.current
      ) {
        const batch = pendingRef.current;
        pendingRef.current = new Map();
        const base = textRef.current;
        let result: string;
        try {
          result = await codexTomlApi.edit(base, [...batch.values()]);
        } catch (error) {
          if (generation !== generationRef.current || !mountedRef.current) {
            return;
          }
          requeue(pendingRef, batch);
          if (textRef.current === base) {
            blockedOnRef.current = base;
            setBlockedError(errorMessage(error));
          }
          continue;
        }
        if (generation !== generationRef.current || !mountedRef.current) {
          return;
        }
        if (textRef.current !== base) {
          // The user typed meanwhile: apply the edits to the new text.
          requeue(pendingRef, batch);
          continue;
        }
        blockedOnRef.current = null;
        setBlockedError(null);
        if (result !== base) {
          textRef.current = result;
          onChangeRef.current(result);
        }
      }
    } finally {
      // After `cancel` a newer flush may own the flag.
      if (generation === generationRef.current) {
        runningRef.current = false;
        settleIdle();
      }
    }
  }, [settleIdle]);

  // A changed text may parse again: retry edits that were waiting on it.
  useEffect(() => {
    if (blockedOnRef.current === null || blockedOnRef.current === text) return;
    if (pendingRef.current.size === 0) {
      blockedOnRef.current = null;
      setBlockedError(null);
      return;
    }
    void flush();
  }, [text, flush]);

  const apply = useCallback(
    (edits: CodexTomlEdit[]) => {
      for (const edit of edits) {
        pendingRef.current.delete(editKey(edit));
        pendingRef.current.set(editKey(edit), edit);
      }
      void flush();
    },
    [flush],
  );

  const cancel = useCallback(() => {
    generationRef.current += 1;
    pendingRef.current = new Map();
    blockedOnRef.current = null;
    runningRef.current = false;
    setBlockedError(null);
    settleIdle();
  }, [settleIdle]);

  const isBusy = useCallback(
    () => runningRef.current || pendingRef.current.size > 0,
    [],
  );

  const whenIdle = useCallback(
    () =>
      new Promise<string>((resolve) => {
        idleWaitersRef.current.push(resolve);
        settleIdle();
      }),
    [settleIdle],
  );

  return useMemo(
    () => ({ apply, cancel, isBusy, whenIdle, blockedError }),
    [apply, cancel, isBusy, whenIdle, blockedError],
  );
}
