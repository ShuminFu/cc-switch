import { focusManager, type QueryClient } from "@tanstack/react-query";

export interface FocusRefetchReport {
  count: number;
  keys: string[];
}

/**
 * Dev-only counter for REF-03's "focusing the window triggers ≤ 5 IPC calls"
 * check: after each window focus, counts the queries react-query starts
 * fetching within `windowMs` and reports them (one query fetch is one
 * command call for nearly every query in this app). Returns an uninstaller.
 */
export function installFocusRefetchProbe(
  client: QueryClient,
  {
    windowMs = 1500,
    report = (r: FocusRefetchReport) =>
      console.debug(
        `[REF-03] window focus refetched ${r.count} queries`,
        r.keys,
      ),
  }: {
    windowMs?: number;
    report?: (r: FocusRefetchReport) => void;
  } = {},
): () => void {
  let collecting: string[] | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const unsubscribeFocus = focusManager.subscribe((focused) => {
    if (!focused) return;
    clearTimeout(timer);
    const keys: string[] = [];
    collecting = keys;
    timer = setTimeout(() => {
      collecting = null;
      report({ count: keys.length, keys });
    }, windowMs);
  });

  const unsubscribeCache = client.getQueryCache().subscribe((event) => {
    if (
      collecting &&
      event.type === "updated" &&
      event.action.type === "fetch"
    ) {
      collecting.push(JSON.stringify(event.query.queryKey));
    }
  });

  return () => {
    clearTimeout(timer);
    unsubscribeFocus();
    unsubscribeCache();
  };
}
