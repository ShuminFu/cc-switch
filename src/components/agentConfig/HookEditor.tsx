import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { ManagedHook } from "@/lib/api/agentConfig";

/** Events whose hooks take a tool matcher (Claude Code docs). */
const MATCHER_EVENTS = new Set(["PreToolUse", "PostToolUse"]);

interface HookEditorProps {
  hook: ManagedHook;
  events: string[];
  onSave: (hook: ManagedHook) => Promise<void>;
  onCancel: () => void;
}

/** AG-05: add or edit one hook command. */
export function HookEditor({
  hook,
  events,
  onSave,
  onCancel,
}: HookEditorProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<ManagedHook>(hook);
  const [saving, setSaving] = useState(false);
  const usesMatcher = MATCHER_EVENTS.has(draft.event);

  const save = async () => {
    setSaving(true);
    try {
      await onSave({
        ...draft,
        matcher: usesMatcher ? draft.matcher : undefined,
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="mb-3 space-y-3 rounded-lg border border-border bg-background/60 p-3">
      <div className="grid gap-3 sm:grid-cols-3">
        <div className="space-y-1">
          <Label htmlFor="hook-event">{t("agentConfig.hooks.event")}</Label>
          <select
            id="hook-event"
            className="h-9 w-full rounded-md border border-input bg-background px-2 text-sm"
            value={draft.event}
            onChange={(e) => setDraft({ ...draft, event: e.target.value })}
          >
            {events.map((ev) => (
              <option key={ev} value={ev}>
                {ev}
              </option>
            ))}
          </select>
        </div>
        <div className="space-y-1">
          <Label htmlFor="hook-matcher">{t("agentConfig.hooks.matcher")}</Label>
          <Input
            id="hook-matcher"
            value={usesMatcher ? (draft.matcher ?? "") : ""}
            disabled={!usesMatcher}
            placeholder="Bash, Edit|Write, *"
            onChange={(e) => setDraft({ ...draft, matcher: e.target.value })}
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor="hook-timeout">{t("agentConfig.hooks.timeout")}</Label>
          <Input
            id="hook-timeout"
            type="number"
            min={1}
            value={draft.timeout ?? ""}
            onChange={(e) =>
              setDraft({
                ...draft,
                timeout: e.target.value ? Number(e.target.value) : undefined,
              })
            }
          />
        </div>
      </div>
      <div className="space-y-1">
        <Label htmlFor="hook-command">{t("agentConfig.hooks.command")}</Label>
        <Input
          id="hook-command"
          className="font-mono text-xs"
          value={draft.command}
          placeholder="jq -r '.tool_input.command' >> ~/.claude/bash.log"
          onChange={(e) => setDraft({ ...draft, command: e.target.value })}
        />
      </div>
      <div className="flex justify-end gap-2">
        <Button variant="outline" size="sm" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button
          size="sm"
          disabled={!draft.command.trim() || saving}
          onClick={() => void save()}
        >
          {saving ? t("common.saving") : t("common.save")}
        </Button>
      </div>
    </div>
  );
}
