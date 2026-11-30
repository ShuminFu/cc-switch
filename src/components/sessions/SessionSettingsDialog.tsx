import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQuery } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { sessionsApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import type { SessionManagerSettings } from "@/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ProviderIcon } from "@/components/ProviderIcon";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Resume templates, data directories and secret masking per provider. */
export function SessionSettingsDialog({
  open,
  onClose,
  onSaved,
}: {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useTranslation();
  const { data: config } = useQuery({
    queryKey: queryKeys.sessionManagerSettings,
    queryFn: () => sessionsApi.getSettings(),
    enabled: open,
  });
  const [draft, setDraft] = useState<SessionManagerSettings | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  useEffect(() => {
    if (open && config) {
      setDraft({
        resumeTemplates: { ...(config.settings.resumeTemplates ?? {}) },
        dataDirs: { ...(config.settings.dataDirs ?? {}) },
        maskSecrets: config.settings.maskSecrets,
      });
    }
    if (!open) setDraft(null);
  }, [open, config]);

  const updateField = (
    field: "resumeTemplates" | "dataDirs",
    providerId: string,
    value: string,
  ) => {
    setDraft((current) =>
      current
        ? {
            ...current,
            [field]: { ...(current[field] ?? {}), [providerId]: value },
          }
        : current,
    );
  };

  const handleSave = async () => {
    if (!draft) return;
    setIsSaving(true);
    try {
      await sessionsApi.saveSettings(draft);
      toast.success(t("sessionManager.settingsSaved"));
      onSaved();
      onClose();
    } catch (error) {
      toast.error(extractErrorMessage(error) || String(error));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="max-w-2xl max-h-[85vh] flex flex-col">
        <DialogHeader>
          <DialogTitle>{t("sessionManager.settingsTitle")}</DialogTitle>
          <DialogDescription>
            {t("sessionManager.settingsDescription")}
          </DialogDescription>
        </DialogHeader>
        <div className="flex-1 overflow-y-auto px-6 py-2 space-y-4">
          {!config || !draft ? (
            <div className="py-8 text-center text-sm text-muted-foreground">
              <RefreshCw className="inline size-4 animate-spin" />
            </div>
          ) : (
            <>
              <label className="flex items-center gap-2 text-sm">
                <Checkbox
                  checked={draft.maskSecrets}
                  onCheckedChange={(checked) =>
                    setDraft({ ...draft, maskSecrets: checked === true })
                  }
                />
                {t("sessionManager.maskSecrets")}
              </label>
              {config.providerIds.map((providerId) => (
                <div key={providerId} className="space-y-1.5">
                  <div className="flex items-center gap-2 text-sm font-medium">
                    <ProviderIcon
                      icon={providerId}
                      name={providerId}
                      size={14}
                    />
                    <span>{providerId}</span>
                  </div>
                  <Input
                    value={draft.resumeTemplates?.[providerId] ?? ""}
                    placeholder={
                      config.defaultTemplates[providerId] ??
                      t("sessionManager.resumeTemplatePlaceholder")
                    }
                    aria-label={t("sessionManager.resumeTemplate")}
                    onChange={(event) =>
                      updateField(
                        "resumeTemplates",
                        providerId,
                        event.target.value,
                      )
                    }
                    className="font-mono text-xs h-8"
                  />
                  <Input
                    value={draft.dataDirs?.[providerId] ?? ""}
                    placeholder={t("sessionManager.dataDirPlaceholder")}
                    aria-label={t("sessionManager.dataDir")}
                    onChange={(event) =>
                      updateField("dataDirs", providerId, event.target.value)
                    }
                    className="font-mono text-xs h-8"
                  />
                </div>
              ))}
            </>
          )}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button
            onClick={() => void handleSave()}
            disabled={!draft || isSaving}
          >
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
