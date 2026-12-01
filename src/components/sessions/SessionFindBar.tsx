import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronUp, X } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import type { useSessionFind } from "./useSessionFind";

/** FEAT-16: Ctrl/Cmd+F find bar inside the session transcript. */
export function SessionFindBar({
  find,
}: {
  find: ReturnType<typeof useSessionFind>;
}) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (find.isOpen) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [find.isOpen]);

  if (!find.isOpen) return null;

  const total = find.matches.length;
  return (
    <div
      className="flex items-center gap-1 px-4 pb-2"
      role="search"
      aria-label={t("sessionManager.find.label")}
    >
      <Input
        ref={inputRef}
        value={find.query}
        onChange={(e) => find.setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            if (e.shiftKey) find.previous();
            else find.next();
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            find.close();
          }
        }}
        placeholder={t("sessionManager.find.placeholder")}
        aria-label={t("sessionManager.find.label")}
        className="h-7 text-xs"
      />
      <span
        className="min-w-[4.5rem] text-center text-xs text-muted-foreground tabular-nums"
        aria-live="polite"
      >
        {find.query.trim()
          ? total > 0
            ? t("sessionManager.find.position", {
                current: find.current + 1,
                total,
              })
            : t("sessionManager.find.noMatches")
          : ""}
      </span>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="h-7 w-7"
        aria-label={t("sessionManager.find.previous")}
        disabled={total === 0}
        onClick={find.previous}
      >
        <ChevronUp className="h-3.5 w-3.5" />
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="h-7 w-7"
        aria-label={t("sessionManager.find.next")}
        disabled={total === 0}
        onClick={find.next}
      >
        <ChevronDown className="h-3.5 w-3.5" />
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="h-7 w-7"
        aria-label={t("sessionManager.find.close")}
        onClick={find.close}
      >
        <X className="h-3.5 w-3.5" />
      </Button>
    </div>
  );
}
