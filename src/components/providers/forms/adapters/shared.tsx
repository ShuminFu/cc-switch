import { useEffect, useMemo, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import type { UseFormReturn } from "react-hook-form";
import { FormField, FormItem, FormMessage } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import JsonEditor from "@/components/JsonEditor";
import { useDarkMode } from "@/hooks/useDarkMode";
import { formatRequestOverrideObject } from "@/lib/requestOverrides";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderFormInitialData } from "./types";

/** Form values for a preset: its (translated) name, links, icon and config. */
export function presetFormValues(
  t: TFunction,
  preset: {
    name: string;
    nameKey?: string;
    websiteUrl?: string;
    icon?: string;
    iconColor?: string;
  },
  settingsConfig: unknown,
): ProviderFormData {
  return {
    name: preset.nameKey ? t(preset.nameKey) : preset.name,
    websiteUrl: preset.websiteUrl ?? "",
    settingsConfig: JSON.stringify(settingsConfig, null, 2),
    icon: preset.icon ?? "",
    iconColor: preset.iconColor ?? "",
  };
}

/** Shows the zod error of the `settingsConfig` field under an editor. */
export function SettingsConfigErrorField({
  form,
}: {
  form: UseFormReturn<ProviderFormData>;
}) {
  return (
    <FormField
      control={form.control}
      name="settingsConfig"
      render={() => (
        <FormItem className="space-y-0">
          <FormMessage />
        </FormItem>
      )}
    />
  );
}

/** Raw JSON editor bound to the form's `settingsConfig` (OpenCode / OpenClaw / Hermes). */
export function JsonSettingsEditor({
  form,
  placeholder,
}: {
  form: UseFormReturn<ProviderFormData>;
  placeholder: string;
}) {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();
  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
        <JsonEditor
          value={form.getValues("settingsConfig")}
          onChange={(config) => form.setValue("settingsConfig", config)}
          placeholder={placeholder}
          rows={14}
          showValidation={true}
          language="json"
          darkMode={isDarkMode}
        />
      </div>
      <SettingsConfigErrorField form={form} />
    </>
  );
}

/**
 * Local-proxy request settings shared by the Claude and Codex adapters:
 * full-URL mode, custom User-Agent and header / body overrides.
 */
export function useProxyRequestSettings(
  initialData: ProviderFormInitialData | undefined,
) {
  const meta = initialData?.meta;
  const [isFullUrl, setIsFullUrl] = useState<boolean>(
    () => meta?.isFullUrl ?? false,
  );
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => meta?.customUserAgent ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState<string>(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.headers),
  );
  const [bodyOverride, setBodyOverride] = useState<string>(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.body),
  );

  // Re-initialise when the form is pointed at another provider.
  useEffect(() => {
    setIsFullUrl(initialData?.meta?.isFullUrl ?? false);
    setCustomUserAgent(initialData?.meta?.customUserAgent ?? "");
    setHeadersOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
    setBodyOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
    );
  }, [initialData]);

  return {
    isFullUrl,
    setIsFullUrl,
    customUserAgent,
    setCustomUserAgent,
    headersOverride,
    setHeadersOverride,
    bodyOverride,
    setBodyOverride,
  };
}

const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export interface ProviderKeyMessages {
  label: string;
  placeholder: string;
  required: string;
  invalid: string;
  duplicate: string;
  hint: string;
  lockedHint: string;
}

/**
 * The user-defined provider key of the additive apps (OpenCode / OpenClaw /
 * Hermes): duplicates against stored + live keys, locked while live.
 */
export function useProviderKeyGuard({
  providerKey,
  providerId,
  isEditMode,
  existingKeys,
  liveProviderIds,
  isLiveProviderIdsLoading,
}: {
  providerKey: string;
  providerId?: string;
  isEditMode: boolean;
  existingKeys: string[];
  liveProviderIds: string[];
  isLiveProviderIdsLoading: boolean;
}) {
  const takenKeys = useMemo(
    () =>
      Array.from(
        new Set(
          [...existingKeys, ...liveProviderIds].filter(
            (key) => key !== providerId,
          ),
        ),
      ),
    [existingKeys, liveProviderIds, providerId],
  );
  const isLockStateLoading = isEditMode && isLiveProviderIdsLoading;
  const isLocked =
    isEditMode && !!providerId && liveProviderIds.includes(providerId);
  const isDuplicate = !isLocked && takenKeys.includes(providerKey);
  const isInvalid =
    providerKey.trim() !== "" && !PROVIDER_KEY_PATTERN.test(providerKey);

  return {
    isLocked,
    isLockStateLoading,
    isDuplicate,
    isInvalid,
    /** Hard error for submit, or `undefined` when the key is acceptable. */
    validate(
      messages: Pick<ProviderKeyMessages, "required" | "invalid" | "duplicate">,
      loadingMessage: string,
    ): string | undefined {
      if (!providerKey.trim()) return messages.required;
      if (!PROVIDER_KEY_PATTERN.test(providerKey)) return messages.invalid;
      if (isLockStateLoading) return loadingMessage;
      if (isDuplicate) return messages.duplicate;
      return undefined;
    },
  };
}

export function ProviderKeyField({
  id,
  value,
  onChange,
  guard,
  messages,
}: {
  id: string;
  value: string;
  onChange: (key: string) => void;
  guard: ReturnType<typeof useProviderKeyGuard>;
  messages: ProviderKeyMessages;
}) {
  const { isLocked, isLockStateLoading, isDuplicate, isInvalid } = guard;
  return (
    <div className="space-y-2">
      <Label htmlFor={id}>
        {messages.label}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={id}
        value={value}
        onChange={(e) =>
          onChange(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, ""))
        }
        placeholder={messages.placeholder}
        disabled={isLocked || isLockStateLoading}
        className={isDuplicate || isInvalid ? "border-destructive" : ""}
      />
      {isDuplicate && (
        <p className="text-xs text-destructive">{messages.duplicate}</p>
      )}
      {isInvalid && (
        <p className="text-xs text-destructive">{messages.invalid}</p>
      )}
      {!isDuplicate && !isInvalid && (
        <p className="text-xs text-muted-foreground">
          {isLocked ? messages.lockedHint : messages.hint}
        </p>
      )}
    </div>
  );
}
