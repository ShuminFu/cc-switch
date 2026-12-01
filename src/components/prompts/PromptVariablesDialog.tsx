import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import type { PromptSettings } from "@/lib/api/prompts";

/** Literal placeholder examples (passed as values so i18next keeps them). */
export const PLACEHOLDER_EXAMPLE = "{{name}}";
export const DEFAULT_EXAMPLE = "{{name|default}}";
const BUILTIN_EXAMPLES = "{{date}}, {{app}}, {{project_name}}, {{project_dir}}";

/** `name = value` lines ⇄ a variables map. */
export function parseVariables(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const eq = trimmed.indexOf("=");
    if (eq <= 0) continue;
    out[trimmed.slice(0, eq).trim()] = trimmed.slice(eq + 1).trim();
  }
  return out;
}

export function formatVariables(
  vars: Record<string, string | undefined>,
): string {
  return Object.entries(vars)
    .filter(([, v]) => v !== undefined)
    .map(([k, v]) => `${k} = ${v}`)
    .join("\n");
}

interface PromptVariablesDialogProps {
  open: boolean;
  settings: PromptSettings | null;
  onSave: (variables: Record<string, string>) => Promise<void>;
  onClose: () => void;
}

/** CA-13: global prompt variables and the active project's values. */
export function PromptVariablesDialog({
  open,
  settings,
  onSave,
  onClose,
}: PromptVariablesDialogProps) {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) setText(formatVariables(settings?.variables ?? {}));
  }, [open, settings]);

  const project = settings?.project;

  const save = async () => {
    setSaving(true);
    try {
      await onSave(parseVariables(text));
      onClose();
    } catch {
      // toast shown by the caller
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{t("prompts.variables.title")}</DialogTitle>
          <DialogDescription>
            {t("prompts.variables.description", {
              placeholder: PLACEHOLDER_EXAMPLE,
            })}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-4 px-6 py-2">
          <div className="space-y-2">
            <Label htmlFor="prompt-variables">
              {t("prompts.variables.global")}
            </Label>
            <Textarea
              id="prompt-variables"
              value={text}
              onChange={(e) => setText(e.target.value)}
              rows={6}
              className="font-mono text-xs"
              placeholder="team = Payments"
            />
          </div>
          <div className="rounded-lg border border-border bg-muted/40 p-3 text-xs text-muted-foreground space-y-1">
            <p>
              {t("prompts.variables.builtins", {
                builtins: BUILTIN_EXAMPLES,
                withDefault: DEFAULT_EXAMPLE,
              })}
            </p>
            {project ? (
              <p>
                {t("prompts.variables.project", { name: project.name })}
                {Object.keys(project.variables).length > 0 &&
                  ` — ${formatVariables(project.variables).replace(/\n/g, ", ")}`}
              </p>
            ) : (
              <p>
                {t("prompts.variables.noProject", {
                  projectName: "{{project_name}}",
                })}
              </p>
            )}
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button onClick={() => void save()} disabled={saving}>
            {saving ? t("common.saving") : t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
