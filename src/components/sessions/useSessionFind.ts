import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { SessionMessage } from "@/types";

/**
 * FEAT-16: find inside one session's transcript. Matches are message
 * indices (case-insensitive substring); `current` walks them with wrap-around
 * and `onNavigate` is called so the caller can scroll the match into view.
 */
export function useSessionFind(
  messages: readonly SessionMessage[],
  onNavigate: (index: number) => void,
) {
  const [isOpen, setIsOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [current, setCurrent] = useState(0);
  const navigateRef = useRef(onNavigate);
  navigateRef.current = onNavigate;

  const matches = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return [];
    const out: number[] = [];
    messages.forEach((m, i) => {
      if (m.content.toLowerCase().includes(needle)) out.push(i);
    });
    return out;
  }, [messages, query]);

  // New query or transcript: jump to the first match.
  useEffect(() => {
    setCurrent(0);
    if (matches.length > 0) navigateRef.current(matches[0]);
  }, [matches]);

  const go = useCallback(
    (delta: number) => {
      if (matches.length === 0) return;
      const next = (current + delta + matches.length) % matches.length;
      setCurrent(next);
      navigateRef.current(matches[next]);
    },
    [current, matches],
  );

  const open = useCallback(() => setIsOpen(true), []);
  const close = useCallback(() => {
    setIsOpen(false);
    setQuery("");
  }, []);

  return {
    isOpen,
    open,
    close,
    query,
    setQuery,
    matches,
    current: matches.length > 0 ? current : -1,
    activeMessageIndex: matches.length > 0 ? matches[current] : null,
    next: () => go(1),
    previous: () => go(-1),
  };
}
