import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  PROVIDER_KEY_I18N,
  isProviderKeyDuplicate,
  isProviderKeyMalformed,
  sanitizeProviderKeyInput,
  type AdditiveAppId,
} from "./helpers/providerKey";

interface ProviderKeyFieldProps {
  appId: AdditiveAppId;
  value: string;
  onChange: (value: string) => void;
  existingKeys: string[];
  isLocked: boolean;
  isLockStateLoading: boolean;
}

/** Provider-key input shared by the OpenCode, OpenClaw and Hermes editors. */
export function ProviderKeyField({
  appId,
  value,
  onChange,
  existingKeys,
  isLocked,
  isLockStateLoading,
}: ProviderKeyFieldProps) {
  const { t } = useTranslation();
  const texts = PROVIDER_KEY_I18N[appId];
  // Keep the exact t() call shape per app (only pass defaultValue when one exists).
  const tr = (suffix: string, defaultValue?: string) =>
    defaultValue === undefined
      ? t(`${texts.prefix}.${suffix}`)
      : t(`${texts.prefix}.${suffix}`, { defaultValue });

  const isDuplicate = isProviderKeyDuplicate({
    key: value,
    existingKeys,
    isLocked,
  });
  const isMalformed = isProviderKeyMalformed(value);

  return (
    <div className="space-y-2">
      <Label htmlFor={`${appId}-key`}>
        {tr("providerKey", texts.labelDefault)}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={`${appId}-key`}
        value={value}
        onChange={(e) => onChange(sanitizeProviderKeyInput(e.target.value))}
        placeholder={tr("providerKeyPlaceholder", texts.placeholderDefault)}
        disabled={isLocked || isLockStateLoading}
        className={isDuplicate || isMalformed ? "border-destructive" : ""}
      />
      {isDuplicate && (
        <p className="text-xs text-destructive">{tr("providerKeyDuplicate")}</p>
      )}
      {isMalformed && (
        <p className="text-xs text-destructive">{tr("providerKeyInvalid")}</p>
      )}
      {!isDuplicate && !isMalformed && (
        <p className="text-xs text-muted-foreground">
          {isLocked
            ? tr("providerKeyLockedHint", texts.lockedHintDefault)
            : tr("providerKeyHint", texts.hintDefault)}
        </p>
      )}
    </div>
  );
}
