import type { SessionMeta } from "@/types";
import type { SessionAnnotation } from "@/types/generated/SessionAnnotation";

/** AG-11: annotations are keyed by provider + session id, never by path. */
export const annotationKey = (providerId: string, sessionId: string) =>
  `${providerId}:${sessionId}`;

export type AnnotationMap = Map<string, SessionAnnotation>;

export function toAnnotationMap(list: SessionAnnotation[]): AnnotationMap {
  return new Map(
    list.map((a) => [annotationKey(a.providerId, a.sessionId), a]),
  );
}

export function annotationFor(
  map: AnnotationMap,
  session: Pick<SessionMeta, "providerId" | "sessionId">,
): SessionAnnotation | undefined {
  return map.get(annotationKey(session.providerId, session.sessionId));
}

/**
 * Split a search string into `#tag` filters and the remaining text, e.g.
 * `"#bug parser"` → `{ tags: ["bug"], text: "parser" }`.
 */
export function parseTagQuery(search: string): {
  tags: string[];
  text: string;
} {
  const tags: string[] = [];
  const words: string[] = [];
  for (const word of search.split(/\s+/)) {
    if (word.startsWith("#") && word.length > 1) {
      tags.push(word.slice(1).toLowerCase());
    } else if (word) {
      words.push(word);
    }
  }
  return { tags, text: words.join(" ") };
}

/** Sessions carrying every tag in `tags` (tag prefixes match). */
export function filterByTags(
  sessions: SessionMeta[],
  tags: string[],
  map: AnnotationMap,
): SessionMeta[] {
  if (tags.length === 0) return sessions;
  return sessions.filter((s) => {
    const own = annotationFor(map, s)?.tags ?? [];
    return tags.every((tag) => own.some((t) => t.startsWith(tag)));
  });
}

/** Pinned sessions first; the order is otherwise kept. */
export function pinnedFirst(
  sessions: SessionMeta[],
  map: AnnotationMap,
): SessionMeta[] {
  if (map.size === 0) return sessions;
  const pinned: SessionMeta[] = [];
  const rest: SessionMeta[] = [];
  for (const s of sessions) {
    (annotationFor(map, s)?.pinned ? pinned : rest).push(s);
  }
  return pinned.length === 0 ? sessions : [...pinned, ...rest];
}

/** Parse a comma / space separated tag input. */
export function parseTagInput(value: string): string[] {
  return value
    .split(/[\s,]+/)
    .map((t) => t.replace(/^#+/, "").trim().toLowerCase())
    .filter(Boolean);
}
