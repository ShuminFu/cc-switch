import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PROVIDER_KEY_PATTERN } from "./adapters/providerKey";

interface ProviderKeyFieldProps {
  /** Input id, e.g. "opencode-key". */
  id: string;
  /** i18n namespace with providerKey* strings, e.g. "opencode.", "hermes.form.". */
  i18nPrefix: string;
  value: string;
  onChange: (value: string) => void;
  isLocked: boolean;
  isLockStateLoading: boolean;
  existingKeys: string[];
}

/**
 * Provider key input of the additive apps (OpenCode / OpenClaw / Hermes),
 * with inline duplicate / format errors (CCS-213).
 */
export function ProviderKeyField({
  id,
  i18nPrefix,
  value,
  onChange,
  isLocked,
  isLockStateLoading,
  existingKeys,
}: ProviderKeyFieldProps) {
  const { t } = useTranslation();
  const isDuplicate = existingKeys.includes(value) && !isLocked;
  const isInvalid = value.trim() !== "" && !PROVIDER_KEY_PATTERN.test(value);

  return (
    <div className="space-y-2">
      <Label htmlFor={id}>
        {t(`${i18nPrefix}providerKey`)}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={id}
        value={value}
        onChange={(e) =>
          onChange(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, ""))
        }
        placeholder={t(`${i18nPrefix}providerKeyPlaceholder`)}
        disabled={isLocked || isLockStateLoading}
        className={isDuplicate || isInvalid ? "border-destructive" : ""}
      />
      {isDuplicate && (
        <p className="text-xs text-destructive">
          {t(`${i18nPrefix}providerKeyDuplicate`)}
        </p>
      )}
      {isInvalid && (
        <p className="text-xs text-destructive">
          {t(`${i18nPrefix}providerKeyInvalid`)}
        </p>
      )}
      {!isDuplicate && !isInvalid && (
        <p className="text-xs text-muted-foreground">
          {isLocked
            ? t(`${i18nPrefix}providerKeyLockedHint`)
            : t(`${i18nPrefix}providerKeyHint`)}
        </p>
      )}
    </div>
  );
}
