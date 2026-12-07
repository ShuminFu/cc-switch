import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import type { AppId, Prompt } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import {
  copyPromptToApps,
  getPromptCopyTargets,
  summarizePromptCopy,
} from "@/lib/promptCopy";

interface CopyPromptDialogProps {
  open: boolean;
  /** App whose prompt is being copied; never offered as a target. */
  appId: AppId;
  prompt: Prompt | null;
  onOpenChange: (open: boolean) => void;
}

const appNameKey = (app: AppId) =>
  app === "claude" ? "apps.claudeCode" : `apps.${app}`;

export function CopyPromptDialog({
  open,
  appId,
  prompt,
  onOpenChange,
}: CopyPromptDialogProps) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const targets = useMemo(
    () => getPromptCopyTargets(appId, settings?.visibleApps),
    [appId, settings?.visibleApps],
  );
  const [selected, setSelected] = useState<AppId[]>([]);
  const [copying, setCopying] = useState(false);

  useEffect(() => {
    if (open) setSelected([]);
  }, [open, prompt?.id]);

  const setChecked = (app: AppId, checked: boolean) => {
    setSelected((prev) =>
      checked
        ? [...prev.filter((a) => a !== app), app]
        : prev.filter((a) => a !== app),
    );
  };

  const chosen = targets.filter((app) => selected.includes(app));

  const handleConfirm = async () => {
    if (!prompt || chosen.length === 0) return;
    setCopying(true);
    try {
      const outcomes = await copyPromptToApps(prompt, chosen);
      for (const outcome of outcomes) {
        if (outcome.status === "created") {
          // Prompt lists are not react-query backed; panels reload on this event.
          window.dispatchEvent(
            new CustomEvent("prompt-imported", {
              detail: { app: outcome.app },
            }),
          );
        }
      }

      const counts = summarizePromptCopy(outcomes);
      const message = t("prompts.copyToResult", counts);
      if (counts.failed > 0) {
        toast.warning(message, {
          description: outcomes
            .flatMap((outcome) =>
              outcome.status === "failed"
                ? [`${t(appNameKey(outcome.app))}: ${outcome.error}`]
                : [],
            )
            .join("\n"),
        });
      } else {
        toast.success(message, { closeButton: true });
      }
      onOpenChange(false);
    } finally {
      setCopying(false);
    }
  };

  return (
    <Dialog open={open && !!prompt} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-sm" zIndex="nested">
        <DialogHeader>
          <DialogTitle>
            {t("prompts.copyToTitle", { name: prompt?.name ?? "" })}
          </DialogTitle>
          <DialogDescription>{t("prompts.copyToHint")}</DialogDescription>
        </DialogHeader>

        <div className="space-y-2 px-6 py-4">
          {targets.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              {t("prompts.copyToNoTargets")}
            </p>
          ) : (
            targets.map((app) => (
              <label
                key={app}
                className="flex cursor-pointer select-none items-center gap-2 text-sm"
              >
                <Checkbox
                  checked={selected.includes(app)}
                  onCheckedChange={(value) => setChecked(app, value === true)}
                  disabled={copying}
                  aria-label={t(appNameKey(app))}
                />
                <span>{t(appNameKey(app))}</span>
              </label>
            ))
          )}
        </div>

        <DialogFooter>
          <Button
            variant="outline"
            onClick={() => onOpenChange(false)}
            disabled={copying}
          >
            {t("common.cancel")}
          </Button>
          <Button
            onClick={handleConfirm}
            disabled={copying || chosen.length === 0}
          >
            {t("common.copy")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
