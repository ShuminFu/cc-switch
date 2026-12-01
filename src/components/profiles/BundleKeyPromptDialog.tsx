import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { providersApi, type AppId } from "@/lib/api";
import type { ProfileBundleImportResult } from "@/lib/api/profiles";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { jsonPointerLabel, setJsonPointer } from "@/utils/jsonPointer";

type MissingSecrets = ProfileBundleImportResult["missingSecrets"][number];

const fieldKey = (m: MissingSecrets, field: string) =>
  `${m.app}\u0000${m.providerId}\u0000${field}`;

/**
 * 导入项目分享包后，为被去除密钥的供应商补填密钥（FEAT-07）。
 * 留空的字段保持原样（之后仍可在供应商编辑页填写）。
 */
export function BundleKeyPromptDialog({
  missing,
  open,
  onClose,
}: {
  missing: MissingSecrets[];
  open: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [values, setValues] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);

  const save = async () => {
    setSaving(true);
    let saved = 0;
    try {
      for (const m of missing) {
        const entered = m.fields
          .map((f) => [f, values[fieldKey(m, f)]?.trim() ?? ""] as const)
          .filter(([, v]) => v !== "");
        if (entered.length === 0) continue;
        const app = m.app as AppId;
        const provider = (await providersApi.getAll(app))[m.providerId];
        if (!provider) continue;
        let settingsConfig = provider.settingsConfig;
        for (const [field, value] of entered) {
          settingsConfig = setJsonPointer(settingsConfig, field, value);
        }
        await providersApi.update({ ...provider, settingsConfig }, app);
        saved += 1;
      }
      await queryClient.invalidateQueries({ queryKey: queryKeys.providersAll });
      if (saved > 0) {
        toast.success(t("profiles.bundle.keysSaved", { count: saved }));
      }
      onClose();
    } catch (error) {
      toast.error(t("profiles.bundle.keysSaveFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && !saving) onClose();
      }}
    >
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{t("profiles.bundle.keysTitle")}</DialogTitle>
          <DialogDescription>
            {t("profiles.bundle.keysDescription")}
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-[50vh] space-y-4 overflow-y-auto px-6">
          {missing.map((m) => (
            <div key={`${m.app}/${m.providerId}`} className="space-y-2">
              <p className="text-sm font-medium">
                {m.providerName}{" "}
                <span className="text-xs text-muted-foreground">({m.app})</span>
              </p>
              {m.fields.map((field) => {
                const key = fieldKey(m, field);
                return (
                  <label key={key} className="block space-y-1">
                    <span className="text-xs text-muted-foreground">
                      {jsonPointerLabel(field)}
                    </span>
                    <Input
                      type="password"
                      autoComplete="off"
                      value={values[key] ?? ""}
                      onChange={(e) =>
                        setValues((prev) => ({
                          ...prev,
                          [key]: e.target.value,
                        }))
                      }
                    />
                  </label>
                );
              })}
            </div>
          ))}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose} disabled={saving}>
            {t("profiles.bundle.keysLater")}
          </Button>
          <Button onClick={() => void save()} disabled={saving}>
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
