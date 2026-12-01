/**
 * Global search across providers, MCP servers, skills and prompts (UX-06).
 *
 * The index is built once per data change; a query is a list of words, where
 * `#tag` words filter by tag and the other words must all appear in the
 * item's name, description or tags. Pure and synchronous so it can be
 * benchmarked (1,000 items must answer in well under 50 ms).
 */

export type SearchKind =
  | "provider"
  | "mcp"
  | "skill"
  | "prompt"
  | "agent"
  | "command";

export interface SearchItem {
  kind: SearchKind;
  id: string;
  /** App for providers and prompts. */
  app?: string;
  title: string;
  subtitle?: string;
  tags: string[];
}

interface IndexedItem {
  item: SearchItem;
  title: string;
  haystack: string;
  tags: string[];
}

export interface SearchIndex {
  items: IndexedItem[];
  allTags: string[];
}

export function buildSearchIndex(items: SearchItem[]): SearchIndex {
  const tagSet = new Map<string, string>();
  const indexed = items.map((item) => {
    const tags = item.tags.map((tag) => tag.toLowerCase());
    item.tags.forEach((tag) => {
      if (!tagSet.has(tag.toLowerCase())) tagSet.set(tag.toLowerCase(), tag);
    });
    return {
      item,
      title: item.title.toLowerCase(),
      haystack: [item.title, item.subtitle ?? "", item.id, ...item.tags]
        .join("\n")
        .toLowerCase(),
      tags,
    };
  });
  return {
    items: indexed,
    allTags: [...tagSet.values()].sort((a, b) => a.localeCompare(b)),
  };
}

export interface ParsedQuery {
  terms: string[];
  tags: string[];
}

export function parseQuery(query: string): ParsedQuery {
  const terms: string[] = [];
  const tags: string[] = [];
  for (const word of query.toLowerCase().split(/\s+/)) {
    if (!word) continue;
    if (word.startsWith("#")) {
      if (word.length > 1) tags.push(word.slice(1));
    } else {
      terms.push(word);
    }
  }
  return { terms, tags };
}

/**
 * Matching items, best first: title prefix > title substring > other
 * fields. `extraTags` (e.g. chips selected in the UI) are ANDed with `#tag`
 * words. An empty query returns nothing unless a tag filter is set.
 */
export function search(
  index: SearchIndex,
  query: string,
  options: { extraTags?: string[]; kinds?: SearchKind[]; limit?: number } = {},
): SearchItem[] {
  const { terms, tags } = parseQuery(query);
  const tagFilter = [
    ...tags,
    ...(options.extraTags ?? []).map((tag) => tag.toLowerCase()),
  ];
  if (terms.length === 0 && tagFilter.length === 0) return [];
  const kinds = options.kinds ? new Set(options.kinds) : null;
  const scored: { item: SearchItem; score: number }[] = [];
  for (const entry of index.items) {
    if (kinds && !kinds.has(entry.item.kind)) continue;
    if (!tagFilter.every((tag) => entry.tags.includes(tag))) continue;
    let score = 0;
    let ok = true;
    for (const term of terms) {
      if (entry.title.startsWith(term)) score += 3;
      else if (entry.title.includes(term)) score += 2;
      else if (entry.haystack.includes(term)) score += 1;
      else {
        ok = false;
        break;
      }
    }
    if (ok) scored.push({ item: entry.item, score });
  }
  scored.sort(
    (a, b) => b.score - a.score || a.item.title.localeCompare(b.item.title),
  );
  return scored.slice(0, options.limit ?? 50).map((s) => s.item);
}
