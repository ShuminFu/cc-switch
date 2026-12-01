import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Lock } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

interface SyncPassphraseFieldProps {
  value?: string;
  onSave: (value: string) => void;
}

/**
 * 同步加密口令（FEAT-12）：设置后 WebDAV / S3 上传的数据库与 Skills 用
 * XChaCha20-Poly1305 加密；其他设备需填写相同口令才能下载。
 */
export function SyncPassphraseField({
  value,
  onSave,
}: SyncPassphraseFieldProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(value ?? "");
  useEffect(() => setDraft(value ?? ""), [value]);

  return (
    <div className="mt-6 space-y-2 border-t border-border/50 pt-4">
      <Label htmlFor="syncPassphrase" className="flex items-center gap-2">
        <Lock className="h-4 w-4" />
        {t("settings.syncEncryption.label")}
      </Label>
      <Input
        id="syncPassphrase"
        type="password"
        autoComplete="new-password"
        value={draft}
        placeholder={t("settings.syncEncryption.placeholder")}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => {
          if (draft !== (value ?? "")) onSave(draft);
        }}
      />
      <p className="text-xs text-muted-foreground">
        {t("settings.syncEncryption.hint")}
      </p>
      {!(value ?? "").trim() && (
        <p className="text-xs text-amber-600 dark:text-amber-400">
          {t("settings.syncEncryption.secretsStrippedHint")}
        </p>
      )}
    </div>
  );
}
