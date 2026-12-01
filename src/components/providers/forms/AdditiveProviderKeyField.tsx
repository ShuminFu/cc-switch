import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { PROVIDER_KEY_PATTERN } from "./helpers/additiveProviderKey";

export type AdditiveKeyApp = "opencode" | "openclaw" | "hermes";

/**
 * Per-app wording of the provider-key field (REF-19). Apart from these keys
 * and fallbacks, the three apps' fields were identical copies.
 */
const KEY_FIELD_TEXT: Record<
  AdditiveKeyApp,
  {
    prefix: string;
    defaults: Partial<
      Record<"providerKey" | "placeholder" | "lockedHint" | "hint", string>
    >;
  }
> = {
  opencode: {
    prefix: "opencode",
    defaults: {
      lockedHint: "该供应商已添加到应用配置中，供应商标识不可修改",
    },
  },
  openclaw: {
    prefix: "openclaw",
    defaults: {
      lockedHint: "该供应商已添加到应用配置中，供应商标识不可修改",
    },
  },
  hermes: {
    prefix: "hermes.form",
    defaults: {
      providerKey: "Provider Key",
      placeholder: "my-provider",
      lockedHint: "This provider is in Hermes config; key is locked.",
      hint: "Lowercase letters, numbers, and hyphens only. Used as the provider name in config.yaml.",
    },
  },
};

/** i18n prefix of the app's provider-key messages (also used by submit validation). */
export function additiveKeyMessagePrefix(app: AdditiveKeyApp): string {
  return KEY_FIELD_TEXT[app].prefix;
}

export interface AdditiveProviderKeyFieldProps {
  app: AdditiveKeyApp;
  value: string;
  onChange: (key: string) => void;
  /** Keys already used by other providers of this app. */
  existingKeys: string[];
  /** The provider is in the live config, so its key can't change. */
  locked: boolean;
  lockStateLoading: boolean;
}

/** Provider-key input for OpenCode, OpenClaw and Hermes (REF-19). */
export function AdditiveProviderKeyField({
  app,
  value,
  onChange,
  existingKeys,
  locked,
  lockStateLoading,
}: AdditiveProviderKeyFieldProps) {
  const { t } = useTranslation();
  const { prefix, defaults } = KEY_FIELD_TEXT[app];
  const text = (key: string, defaultValue?: string) =>
    defaultValue === undefined
      ? t(`${prefix}.${key}`)
      : t(`${prefix}.${key}`, { defaultValue });

  const duplicate = existingKeys.includes(value) && !locked;
  const invalid = value.trim() !== "" && !PROVIDER_KEY_PATTERN.test(value);
  const id = `${app}-key`;

  return (
    <div className="space-y-2">
      <Label htmlFor={id}>
        {text("providerKey", defaults.providerKey)}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={id}
        value={value}
        onChange={(e) =>
          onChange(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, ""))
        }
        placeholder={text("providerKeyPlaceholder", defaults.placeholder)}
        disabled={locked || lockStateLoading}
        className={duplicate || invalid ? "border-destructive" : ""}
      />
      {duplicate && (
        <p className="text-xs text-destructive">
          {text("providerKeyDuplicate")}
        </p>
      )}
      {invalid && (
        <p className="text-xs text-destructive">{text("providerKeyInvalid")}</p>
      )}
      {!duplicate && !invalid && (
        <p className="text-xs text-muted-foreground">
          {locked
            ? text("providerKeyLockedHint", defaults.lockedHint)
            : text("providerKeyHint", defaults.hint)}
        </p>
      )}
    </div>
  );
}
