import { Fragment } from "react";

/**
 * UX-11: renders a search snippet from the backend, where `\u0001` and
 * `\u0002` surround the matched text. The text is already masked.
 */
export function SessionSearchSnippet({ snippet }: { snippet: string }) {
  const parts = snippet.split("\u0001");
  return (
    <span className="line-clamp-2 break-all text-[11px] text-muted-foreground">
      {parts.map((part, i) => {
        if (i === 0) return <Fragment key={i}>{part}</Fragment>;
        const end = part.indexOf("\u0002");
        if (end < 0) return <Fragment key={i}>{part}</Fragment>;
        return (
          <Fragment key={i}>
            <mark className="rounded-sm bg-yellow-200/70 px-0.5 text-foreground dark:bg-yellow-500/30">
              {part.slice(0, end)}
            </mark>
            {part.slice(end + 1)}
          </Fragment>
        );
      })}
    </span>
  );
}
