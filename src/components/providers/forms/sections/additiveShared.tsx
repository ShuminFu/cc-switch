import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import type { ProviderKeyState } from "../adapters";
import { ProviderKeyField } from "../ProviderKeyField";
import type { ProviderFormSectionProps } from "./types";

/** Props of the additive-app sections (OpenCode / OpenClaw / Hermes). */
export interface AdditiveSectionProps extends ProviderFormSectionProps {
  isDarkMode: boolean;
  /**
   * Render the basic fields (name, website, ...) with the provider key
   * input in front of the name.
   */
  renderBasicFields: (beforeNameSlot?: ReactNode) => ReactNode;
}

/**
 * Lock / duplicate state of an additive provider key: an edited provider
 * that is live in the app's config cannot be re-keyed, and a key must not
 * collide with another stored or live provider.
 */
export function providerKeyLockState({
  providerKey,
  providerId,
  isEditMode,
  storedKeys,
  liveKeys,
  isLiveKeysLoading,
}: {
  providerKey: string;
  providerId: string | undefined;
  isEditMode: boolean;
  storedKeys: string[];
  liveKeys: string[];
  isLiveKeysLoading: boolean;
}): ProviderKeyState {
  return {
    providerKey,
    existingKeys: Array.from(
      new Set([...storedKeys, ...liveKeys].filter((key) => key !== providerId)),
    ),
    isLockStateLoading: isEditMode && isLiveKeysLoading,
    isLocked:
      isEditMode && providerId !== undefined && liveKeys.includes(providerId),
  };
}

/** The provider key input of an additive app. */
export function AdditiveProviderKeyField({
  id,
  i18nPrefix,
  keyState,
  onChange,
}: {
  id: string;
  i18nPrefix: string;
  keyState: ProviderKeyState;
  onChange: (value: string) => void;
}) {
  return (
    <ProviderKeyField
      id={id}
      i18nPrefix={i18nPrefix}
      value={keyState.providerKey}
      onChange={onChange}
      isLocked={keyState.isLocked}
      isLockStateLoading={keyState.isLockStateLoading}
      existingKeys={keyState.existingKeys}
    />
  );
}

/** The settingsConfig JSON editor of an additive app. */
export function AdditiveConfigEditor({
  value,
  onChange,
  placeholder,
  isDarkMode,
}: {
  value: string;
  onChange: (config: string) => void;
  placeholder: string;
  isDarkMode: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2">
      <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
      <JsonEditor
        value={value}
        onChange={onChange}
        placeholder={placeholder}
        rows={14}
        showValidation={true}
        language="json"
        darkMode={isDarkMode}
      />
    </div>
  );
}
