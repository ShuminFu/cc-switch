import type { ModelRoutingRule } from "@/types/proxy";

/** ASCII-only lowercasing, like Rust's `to_ascii_lowercase`. */
const asciiLower = (value: string) =>
  value.replace(/[A-Z]/g, (c) => c.toLowerCase());

/**
 * `*`-only glob match, case-insensitive for ASCII letters. Mirrors
 * `glob_match` / `ModelRoutingRule::matches` in src-tauri/src/proxy/routing.rs
 * so the live preview agrees with the proxy.
 */
export function globMatch(pattern: string, text: string): boolean {
  const p = asciiLower(pattern);
  const t = asciiLower(text);
  let pi = 0;
  let ti = 0;
  let star: [number, number] | null = null;
  while (ti < t.length) {
    if (pi < p.length && p[pi] === "*") {
      star = [pi, ti];
      pi += 1;
    } else if (pi < p.length && p[pi] === t[ti]) {
      pi += 1;
      ti += 1;
    } else if (star) {
      pi = star[0] + 1;
      ti = star[1] + 1;
      star = [star[0], star[1] + 1];
    } else {
      return false;
    }
  }
  while (pi < p.length && p[pi] === "*") pi += 1;
  return pi === p.length;
}

/** Index of the first rule whose pattern matches `model` (first match wins). */
export function firstMatchingRule(
  rules: readonly ModelRoutingRule[],
  model: string,
): number {
  return rules.findIndex((rule) => globMatch(rule.pattern, model));
}

/** Label the proxy writes into the request trace: name, else the pattern. */
export function ruleLabel(rule: ModelRoutingRule): string {
  return rule.name.trim() === "" ? rule.pattern : rule.name;
}

export const emptyRule = (): ModelRoutingRule => ({
  name: "",
  pattern: "",
  providers: [],
  strategy: null,
  exclusive: false,
});

/** Move the item at `from` by `delta` places; out-of-range moves are no-ops. */
export function moveItem<T>(items: readonly T[], from: number, delta: number) {
  const to = from + delta;
  if (from < 0 || from >= items.length || to < 0 || to >= items.length) {
    return [...items];
  }
  const next = [...items];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return next;
}

/**
 * Tick or untick `id` in a rule's provider list. The proxy treats the list as
 * preference order, so queued providers are kept in failover-queue order
 * (the order the checkboxes show), whatever order they were ticked in. Ids no
 * longer in the queue keep their relative order after the queued ones, so
 * they stay visible and removable instead of silently changing priority.
 */
export function toggleRuleProvider(
  selected: readonly string[],
  queueIds: readonly string[],
  id: string,
  checked: boolean,
): string[] {
  const keep = (candidate: string) =>
    candidate === id ? checked : selected.includes(candidate);
  const queued = queueIds.filter(keep);
  const stale = selected.filter(
    (candidate) => !queueIds.includes(candidate) && keep(candidate),
  );
  return [...queued, ...stale];
}

/** Rule provider ids that are not in the failover queue any more. */
export function staleRuleProviders(
  selected: readonly string[],
  queueIds: readonly string[],
): string[] {
  return selected.filter((id) => !queueIds.includes(id));
}
