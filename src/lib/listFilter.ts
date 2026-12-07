/** Lists longer than this get a search box (see `ListSearchInput`). */
export const LIST_SEARCH_MIN_ITEMS = 5;

/** Splits a search query into lower-cased terms; blank queries give none. */
export const parseQueryTerms = (query: string): string[] =>
  query.trim().toLowerCase().split(/\s+/).filter(Boolean);

/** True when every term occurs in `haystackLower` (already lower-cased). */
export const matchesTerms = (haystackLower: string, terms: string[]): boolean =>
  terms.every((term) => haystackLower.includes(term));

/**
 * Case-insensitive substring search over `fields`: every whitespace-separated
 * term of `query` must occur in at least one field. A blank query matches.
 */
export const matchesQuery = (
  fields: Array<string | null | undefined>,
  query: string,
): boolean => {
  const terms = parseQueryTerms(query);
  if (terms.length === 0) return true;
  return matchesTerms(fields.filter(Boolean).join("\n").toLowerCase(), terms);
};
