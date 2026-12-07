import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  PROVIDER_KEY_I18N,
  isProviderKeyFormatValid,
  sanitizeProviderKeyInput,
  translateProviderKeyMessage,
  type ProviderKeyApp,
  type ProviderKeyMessage,
} from "./helpers/providerKey";

interface ProviderKeyFieldProps {
  app: ProviderKeyApp;
  value: string;
  onChange: (key: string) => void;
  existingKeys: readonly string[];
  isLocked: boolean;
  isLockStateLoading: boolean;
}

export function ProviderKeyField({
  app,
  value,
  onChange,
  existingKeys,
  isLocked,
  isLockStateLoading,
}: ProviderKeyFieldProps) {
  const { t } = useTranslation();
  const messages = PROVIDER_KEY_I18N[app];
  const message = (entry: ProviderKeyMessage) =>
    translateProviderKeyMessage(t, entry);

  const inputId = `${app}-key`;
  const isDuplicate = existingKeys.includes(value) && !isLocked;
  const isFormatInvalid =
    value.trim() !== "" && !isProviderKeyFormatValid(value);

  return (
    <div className="space-y-2">
      <Label htmlFor={inputId}>
        {message(messages.label)}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={inputId}
        value={value}
        onChange={(e) => onChange(sanitizeProviderKeyInput(e.target.value))}
        placeholder={message(messages.placeholder)}
        disabled={isLocked || isLockStateLoading}
        className={isDuplicate || isFormatInvalid ? "border-destructive" : ""}
      />
      {isDuplicate && (
        <p className="text-xs text-destructive">
          {message(messages.duplicate)}
        </p>
      )}
      {isFormatInvalid && (
        <p className="text-xs text-destructive">{message(messages.invalid)}</p>
      )}
      {!isDuplicate && !isFormatInvalid && (
        <p className="text-xs text-muted-foreground">
          {message(isLocked ? messages.lockedHint : messages.hint)}
        </p>
      )}
    </div>
  );
}
