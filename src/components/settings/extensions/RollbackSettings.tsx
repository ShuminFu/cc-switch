import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { toast } from "@/lib/toast";
import { commands } from "@/types/generated/commands";

/**
 * PL-10: go back to the version kept before the last update. Refused by
 * the backend when the database is newer than that version can read.
 */
export function RollbackSettings() {
  const { t, i18n } = useTranslation();
  const { data: info } = useQuery({
    queryKey: ["rollbackInfo"],
    queryFn: () => commands.getRollbackInfo(),
  });
  const [confirming, setConfirming] = useState(false);
  const [running, setRunning] = useState(false);

  const rollback = async () => {
    setConfirming(false);
    setRunning(true);
    try {
      await commands.rollbackToPreviousVersion();
    } catch (error) {
      toast.error(t("settings.extensions.rollback.failed"), { error });
      setRunning(false);
    }
  };

  return (
    <section className="space-y-2" data-setting-id="rollback">
      <div className="flex items-center gap-2">
        <Undo2 className="size-4 text-violet-500" />
        <h4 className="text-sm font-medium">
          {t("settings.extensions.rollback.title")}
        </h4>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.extensions.rollback.description")}
      </p>
      {!info ? (
        <p className="text-xs text-muted-foreground">
          {t("settings.extensions.rollback.none")}
        </p>
      ) : (
        <div className="flex items-center justify-between gap-3 rounded-lg border border-border-default p-3">
          <div className="text-xs">
            <div className="text-sm font-medium">
              {t("settings.extensions.rollback.available", {
                version: info.version,
              })}
            </div>
            <div className="text-muted-foreground">
              {t("settings.extensions.rollback.keptAt", {
                when: new Date(info.createdAt).toLocaleString(i18n.language),
              })}
            </div>
            {!info.compatible && (
              <div className="text-amber-600 dark:text-amber-400">
                {t("settings.extensions.rollback.incompatible", {
                  current: info.currentSchemaVersion,
                  supported: info.schemaVersion,
                })}
              </div>
            )}
          </div>
          <Button
            size="sm"
            variant="outline"
            disabled={!info.compatible || running}
            onClick={() => setConfirming(true)}
          >
            {t("settings.extensions.rollback.button")}
          </Button>
        </div>
      )}
      {info && (
        <ConfirmDialog
          isOpen={confirming}
          title={t("settings.extensions.rollback.confirmTitle", {
            version: info.version,
          })}
          message={t("settings.extensions.rollback.confirmMessage")}
          onConfirm={() => void rollback()}
          onCancel={() => setConfirming(false)}
        />
      )}
    </section>
  );
}
