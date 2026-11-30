import FlexSearch from "flexsearch";

/**
 * Global search index (CCS-726): one in-memory FlexSearch index per result
 * type over providers, sessions, prompts, skills and MCP servers. Session
 * transcripts are not indexed here; the palette merges hits from the
 * backend session FTS index (CCS-305) for those.
 */
export type SearchResultType =
  | "provider"
  | "session"
  | "prompt"
  | "skill"
  | "mcp";

export const SEARCH_RESULT_TYPES: readonly SearchResultType[] = [
  "provider",
  "session",
  "prompt",
  "skill",
  "mcp",
];

export interface SearchDocument<T = unknown> {
  type: SearchResultType;
  /** Unique within its type. */
  id: string;
  title: string;
  /** Secondary line (app, directory, …). */
  subtitle?: string;
  /** Longer text shown in the preview pane; also indexed. */
  preview?: string;
  /** Extra indexed words that are not displayed. */
  keywords?: string[];
  /** Sort key for ties (newer first). */
  timestamp?: number;
  data: T;
}

export type SearchResults = Partial<Record<SearchResultType, SearchDocument[]>>;

const MAX_INDEXED_PREVIEW = 400;

export class GlobalSearchIndex {
  private readonly indexes = new Map<
    SearchResultType,
    InstanceType<typeof FlexSearch.Index>
  >();
  private readonly docs = new Map<SearchResultType, SearchDocument[]>();

  constructor(documents: Iterable<SearchDocument> = []) {
    for (const type of SEARCH_RESULT_TYPES) {
      this.indexes.set(
        type,
        new FlexSearch.Index({ tokenize: "forward", resolution: 9 }),
      );
      this.docs.set(type, []);
    }
    this.addAll(documents);
  }

  addAll(documents: Iterable<SearchDocument>) {
    for (const doc of documents) {
      const list = this.docs.get(doc.type)!;
      const position = list.length;
      list.push(doc);
      this.indexes
        .get(doc.type)!
        .add(
          position,
          [
            doc.title,
            doc.subtitle,
            doc.preview?.slice(0, MAX_INDEXED_PREVIEW),
            ...(doc.keywords ?? []),
          ]
            .filter(Boolean)
            .join(" "),
        );
    }
  }

  size(type?: SearchResultType): number {
    if (type) return this.docs.get(type)!.length;
    let total = 0;
    for (const list of this.docs.values()) total += list.length;
    return total;
  }

  /** Matches per type, best first, at most `limit` per type. */
  search(query: string, limit = 8): SearchResults {
    const needle = query.trim();
    const results: SearchResults = {};
    if (!needle) return results;
    for (const type of SEARCH_RESULT_TYPES) {
      const list = this.docs.get(type)!;
      if (list.length === 0) continue;
      const hits = this.indexes
        .get(type)!
        .search(needle, { limit }) as number[];
      if (hits.length > 0) results[type] = hits.map((i) => list[i]);
    }
    return results;
  }
}

/**
 * Adds backend transcript hits (session FTS) that the metadata index did
 * not already return, keeping metadata matches first.
 */
export function mergeSessionHits(
  results: SearchResults,
  hits: readonly SearchDocument[],
  limit = 8,
): SearchResults {
  if (hits.length === 0) return results;
  const existing = results.session ?? [];
  const seen = new Set(existing.map((d) => d.id));
  const merged = [...existing];
  for (const hit of hits) {
    if (merged.length >= limit) break;
    if (seen.has(hit.id)) {
      // Prefer the transcript snippet as preview for an existing match.
      const index = merged.findIndex((d) => d.id === hit.id);
      if (hit.preview && index >= 0 && !merged[index].preview) {
        merged[index] = { ...merged[index], preview: hit.preview };
      }
      continue;
    }
    seen.add(hit.id);
    merged.push(hit);
  }
  return { ...results, session: merged };
}
