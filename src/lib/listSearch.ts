/**
 * UX-07: shared list filtering. Every word of the query must occur in one of
 * the item's fields (case-insensitive, width-normalised).
 */
export function normaliseSearchText(value: string): string {
  return value.normalize("NFKC").toLocaleLowerCase();
}

export function matchesSearch(
  fields: ReadonlyArray<string | null | undefined>,
  query: string,
): boolean {
  const words = normaliseSearchText(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const haystack = normaliseSearchText(
    fields.filter((f): f is string => typeof f === "string").join("\n"),
  );
  return words.every((w) => haystack.includes(w));
}

export function filterBySearch<T>(
  items: readonly T[],
  query: string,
  fields: (item: T) => ReadonlyArray<string | null | undefined>,
): T[] {
  if (!query.trim()) return [...items];
  return items.filter((item) => matchesSearch(fields(item), query));
}

const URL_KEY = /(base_?url|baseurl|endpoint|api_?url|host)$/i;
const MODEL_KEY = /model/i;
const TOML_VALUE =
  /^\s*(base_url|model|model_provider|[a-z_]*model)\s*=\s*"([^"]*)"/gim;

/**
 * Base URLs and model ids found anywhere in a provider's config (JSON env /
 * nested objects, or TOML text such as Codex's `config`). Generic on
 * purpose: no per-app branching (REF-10).
 */
export function providerConfigSearchFields(config: unknown): string[] {
  const out: string[] = [];
  const visit = (value: unknown, key: string, depth: number) => {
    if (depth > 6 || value == null) return;
    if (typeof value === "string") {
      if (URL_KEY.test(key) || MODEL_KEY.test(key)) out.push(value);
      if (value.includes("\n") && value.includes("=")) {
        for (const m of value.matchAll(TOML_VALUE)) out.push(m[2]);
      }
      return;
    }
    if (Array.isArray(value)) {
      if (MODEL_KEY.test(key)) {
        for (const v of value) if (typeof v === "string") out.push(v);
      }
      value.forEach((v) => visit(v, key, depth + 1));
      return;
    }
    if (typeof value === "object") {
      for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
        // Model maps keyed by model id (e.g. OpenCode `models`)
        if (MODEL_KEY.test(key) && v && typeof v === "object") out.push(k);
        visit(v, k, depth + 1);
      }
    }
  };
  visit(config, "", 0);
  return out;
}
