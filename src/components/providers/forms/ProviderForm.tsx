import type { ComponentType } from "react";
import type { AppId } from "@/lib/api";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import { ProviderFormShell } from "./ProviderFormShell";
import { PROVIDER_FORM_ADAPTERS } from "./adapters/registry";
import type {
  ProviderFormAppId,
  ProviderFormInitialData,
  ProviderFormValues,
} from "./adapters/types";

export { normalizeCodexCatalogModelsForSave } from "./adapters/useCodexFormAdapter";
export type { ProviderFormValues } from "./adapters/types";

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  initialData?: ProviderFormInitialData;
  showButtons?: boolean;
  isProxyTakeover?: boolean;
}

/** Apps with a form of their own instead of a ProviderFormShell adapter. */
const STANDALONE_FORMS: Partial<
  Record<AppId, ComponentType<ProviderFormProps>>
> = {
  "claude-desktop":
    ClaudeDesktopProviderForm as ComponentType<ProviderFormProps>,
  grokbuild: GrokBuildProviderForm,
};

export function ProviderForm(props: ProviderFormProps) {
  const Standalone = STANDALONE_FORMS[props.appId];
  if (Standalone) {
    return <Standalone {...props} />;
  }

  const registration = PROVIDER_FORM_ADAPTERS[props.appId as ProviderFormAppId];
  // Keyed by app: only the active app's adapter hooks are mounted.
  return <ProviderFormShell key={props.appId} {...props} {...registration} />;
}
