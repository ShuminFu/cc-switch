import { useState } from "react";
import { Lock } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

interface SyncEncryptionSettingsProps {
  value?: string;
  onSave: (passphrase: string | undefined) => unknown;
}

/**
 * FEAT-07: optional passphrase for end-to-end encrypted WebDAV/S3 sync.
 * Every device that syncs must use the same passphrase.
 */
export function SyncEncryptionSettings({
  value,
  onSave,
}: SyncEncryptionSettingsProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(value ?? "");
  const enabled = !!value;
  const dirty = draft !== (value ?? "");
  const tooShort = draft.length > 0 && draft.length < 8;

  return (
    <section className="mt-6 space-y-2 rounded-lg border border-border/60 p-4">
      <header className="flex items-center gap-2">
        <Lock className="size-4 text-emerald-500" />
        <h4 className="text-sm font-medium">
          {t("settings.syncEncryption.title")}
        </h4>
        <span
          className={
            enabled
              ? "text-xs text-emerald-600 dark:text-emerald-400"
              : "text-xs text-muted-foreground"
          }
          data-testid="sync-encryption-status"
        >
          {enabled
            ? t("settings.syncEncryption.on")
            : t("settings.syncEncryption.off")}
        </span>
      </header>
      <p className="text-xs text-muted-foreground">
        {t("settings.syncEncryption.description")}
      </p>
      <div className="flex gap-2">
        <Input
          type="password"
          autoComplete="new-password"
          aria-label={t("settings.syncEncryption.passphrase")}
          placeholder={t("settings.syncEncryption.passphrase")}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
        />
        <Button
          type="button"
          size="sm"
          disabled={!dirty || tooShort}
          onClick={() => void onSave(draft || undefined)}
        >
          {t("common.save")}
        </Button>
      </div>
      {tooShort && (
        <p className="text-xs text-destructive">
          {t("settings.syncEncryption.tooShort")}
        </p>
      )}
    </section>
  );
}
