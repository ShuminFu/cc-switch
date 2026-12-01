import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Pin, PinOff, Tag } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { SessionMeta } from "@/types";
import type { SessionAnnotation } from "@/lib/api/sessions";
import { parseTagInput } from "./annotations";

interface SessionAnnotationEditorProps {
  session: SessionMeta;
  annotation?: SessionAnnotation;
  onSave: (annotation: SessionAnnotation) => void;
}

/** AG-11: pin, tags and a note for the selected session. */
export function SessionAnnotationEditor({
  session,
  annotation,
  onSave,
}: SessionAnnotationEditorProps) {
  const { t } = useTranslation();
  const pinned = annotation?.pinned ?? false;
  const [editing, setEditing] = useState(false);
  const [tags, setTags] = useState("");
  const [note, setNote] = useState("");

  // Reset the inputs when another session (or a saved value) is shown.
  useEffect(() => {
    setTags((annotation?.tags ?? []).join(", "));
    setNote(annotation?.note ?? "");
  }, [annotation]);
  useEffect(() => {
    setEditing(false);
  }, [session.providerId, session.sessionId]);

  const save = (patch: Partial<SessionAnnotation>) =>
    onSave({
      providerId: session.providerId,
      sessionId: session.sessionId,
      pinned,
      note: annotation?.note,
      tags: annotation?.tags ?? [],
      ...patch,
    });

  const commit = () => {
    const nextTags = parseTagInput(tags);
    const nextNote = note.trim();
    if (
      nextTags.join(",") !== (annotation?.tags ?? []).join(",") ||
      nextNote !== (annotation?.note ?? "")
    ) {
      save({ tags: nextTags, note: nextNote || undefined });
    }
    setEditing(false);
  };

  return (
    <div className="mt-2 space-y-1.5" data-testid="session-annotations">
      <div className="flex flex-wrap items-center gap-1.5">
        <Button
          type="button"
          variant={pinned ? "secondary" : "ghost"}
          size="sm"
          className="h-7 gap-1 px-2 text-xs"
          aria-pressed={pinned}
          onClick={() => save({ pinned: !pinned })}
        >
          {pinned ? <PinOff className="size-3" /> : <Pin className="size-3" />}
          {pinned
            ? t("sessionManager.annotations.unpin")
            : t("sessionManager.annotations.pin")}
        </Button>
        <Button
          type="button"
          variant={editing ? "secondary" : "ghost"}
          size="sm"
          className="h-7 gap-1 px-2 text-xs"
          aria-expanded={editing}
          onClick={() => (editing ? commit() : setEditing(true))}
        >
          <Tag className="size-3" />
          {t("sessionManager.annotations.tags")}
        </Button>
        {!editing &&
          (annotation?.tags ?? []).map((tag) => (
            <span
              key={tag}
              className="rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground"
            >
              #{tag}
            </span>
          ))}
      </div>
      {!editing && annotation?.note && (
        <p className="whitespace-pre-wrap text-xs text-muted-foreground">
          {annotation.note}
        </p>
      )}
      {editing && (
        <div className="space-y-1.5">
          <Input
            value={tags}
            onChange={(e) => setTags(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") commit();
            }}
            placeholder={t("sessionManager.annotations.tagsPlaceholder")}
            aria-label={t("sessionManager.annotations.tags")}
            className="h-7 text-xs"
          />
          <textarea
            value={note}
            onChange={(e) => setNote(e.target.value)}
            rows={2}
            aria-label={t("sessionManager.annotations.note")}
            placeholder={t("sessionManager.annotations.notePlaceholder")}
            className="w-full resize-y rounded-md border border-input bg-background px-2 py-1 text-xs"
          />
          <div className="flex justify-end gap-1.5">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-7 text-xs"
              onClick={() => setEditing(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              className="h-7 text-xs"
              onClick={commit}
            >
              {t("common.save")}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
