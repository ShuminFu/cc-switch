import React, { useState } from "react";
import { Play, Wand2, Save } from "lucide-react";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { Plugin } from "prettier";
import * as prettier from "prettier/standalone";
import * as parserBabel from "prettier/parser-babel";
import * as pluginEstree from "prettier/plugins/estree";
import type { Provider, UsageScript } from "@/types";
import { usageApi, settingsApi, type AppId } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { invalidateSettings, usageKeys } from "@/lib/query/keys";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { TemplateType } from "@/config/constants";
import {
  buildSavePayload,
  inferInitialTemplate,
  initialScript,
  isOfficialSubscriptionProvider,
  needsScript,
  scriptForTemplate,
  visibleTemplates,
  type UsageCredentials,
} from "./usageScript/templates";
import { runUsageTest } from "./usageScript/runUsageTest";
import { TemplateDetails, TemplatePicker } from "./usageScript/TemplatePicker";
import { CredentialFields } from "./usageScript/CredentialFields";
import { QueryTimingFields } from "./usageScript/QueryTimingFields";
import { ScriptEditorSection } from "./usageScript/ScriptEditorSection";

interface UsageScriptModalProps {
  provider: Provider;
  appId: AppId;
  isOpen: boolean;
  onClose: () => void;
  onSave: (script: UsageScript) => void;
}

const PRETTIER_PLUGINS = [parserBabel, pluginEstree] as unknown as Plugin[];

/**
 * Loads the provider's effective usage credentials from the backend
 * (Provider::resolve_usage_credentials) before showing the editor, so the
 * per-app credential logic lives in one place.
 */
const UsageScriptModal: React.FC<UsageScriptModalProps> = (props) => {
  const { t } = useTranslation();
  const { provider, appId, isOpen, onClose } = props;
  const { data: credentials, isError } = useQuery({
    queryKey: usageKeys.credentials(
      appId,
      provider.id,
      provider.settingsConfig,
    ),
    queryFn: async (): Promise<UsageCredentials> => {
      const resolved = await usageApi.resolveCredentials(
        appId,
        provider.settingsConfig,
      );
      return {
        apiKey: resolved.apiKey || undefined,
        baseUrl: resolved.baseUrl?.trim() || undefined,
      };
    },
    staleTime: Infinity,
    retry: false,
  });

  if (!credentials && !isError) {
    return (
      <FullScreenPanel
        isOpen={isOpen}
        title={`${t("usageScript.title")} - ${provider.name}`}
        onClose={onClose}
      >
        {null}
      </FullScreenPanel>
    );
  }
  return <UsageScriptEditor {...props} credentials={credentials ?? {}} />;
};

function UsageScriptEditor({
  provider,
  appId,
  isOpen,
  onClose,
  onSave,
  credentials,
}: UsageScriptModalProps & { credentials: UsageCredentials }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settingsData } = useSettingsQuery();
  const [showUsageConfirm, setShowUsageConfirm] = useState(false);
  const [testing, setTesting] = useState(false);
  const isOfficial = isOfficialSubscriptionProvider(provider, appId);

  const [script, setScript] = useState<UsageScript>(() =>
    initialScript(provider, credentials, isOfficial, t),
  );
  const [template, setTemplate] = useState<TemplateType>(() =>
    inferInitialTemplate(provider, credentials, isOfficial),
  );
  const updateScript = (patch: Partial<UsageScript>) =>
    setScript((prev) => ({ ...prev, ...patch }));
  const usesScript = needsScript(template);

  // Values injected for {{apiKey}}/{{baseUrl}}: non-empty script values first
  // (older configs may carry them), else the provider's own credentials.
  const scriptCredentials: UsageCredentials = {
    apiKey: script.apiKey?.trim() || credentials.apiKey,
    baseUrl: script.baseUrl?.trim().replace(/\/+$/, "") || credentials.baseUrl,
  };

  const handleEnableToggle = (checked: boolean) => {
    if (checked && !settingsData?.usageConfirmed) {
      setShowUsageConfirm(true);
    } else {
      updateScript({ enabled: checked });
    }
  };

  const handleUsageConfirm = async () => {
    setShowUsageConfirm(false);
    try {
      if (settingsData) {
        await settingsApi.save({ usageConfirmed: true });
        await invalidateSettings(queryClient);
      }
    } catch (error) {
      console.error("Failed to save usage confirmed:", error);
    }
    updateScript({ enabled: true });
  };

  const handleSave = () => {
    // Native templates have no script to validate.
    if (usesScript && script.enabled) {
      if (!script.code.trim()) {
        toast.error(t("usageScript.scriptEmpty"));
        return;
      }
      if (!script.code.includes("return")) {
        toast.error(t("usageScript.mustHaveReturn"), { duration: 5000 });
        return;
      }
    }
    onSave(buildSavePayload(script, template));
    onClose();
  };

  const handleTest = async () => {
    setTesting(true);
    try {
      await runUsageTest({
        template,
        script,
        credentials,
        provider,
        appId,
        queryClient,
        t,
      });
    } finally {
      setTesting(false);
    }
  };

  const handleFormat = async () => {
    try {
      const formatted = await prettier.format(script.code, {
        parser: "babel",
        plugins: PRETTIER_PLUGINS,
        semi: true,
        singleQuote: false,
        tabWidth: 2,
        printWidth: 80,
      });
      updateScript({ code: formatted.trim() });
      toast.success(t("usageScript.formatSuccess"), {
        duration: 1000,
        closeButton: true,
      });
    } catch (error: unknown) {
      const message = error instanceof Error ? error.message : undefined;
      toast.error(
        `${t("usageScript.formatFailed")}: ${message || t("jsonEditor.invalidJson")}`,
        { duration: 3000 },
      );
    }
  };

  const handleSelectTemplate = (next: TemplateType) => {
    setScript((prev) => scriptForTemplate(prev, next, credentials, t));
    setTemplate(next);
  };

  const footer = (
    <>
      <div className="flex gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={handleTest}
          disabled={!script.enabled || testing}
        >
          <Play size={14} className="mr-1" />
          {testing ? t("usageScript.testing") : t("usageScript.testScript")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={handleFormat}
          disabled={!script.enabled || !usesScript}
          title={t("usageScript.format")}
        >
          <Wand2 size={14} className="mr-1" />
          {t("usageScript.format")}
        </Button>
      </div>

      <div className="flex gap-2">
        <Button
          variant="outline"
          onClick={onClose}
          className="border-border/20 hover:bg-accent hover:text-accent-foreground"
        >
          {t("common.cancel")}
        </Button>
        <Button
          onClick={handleSave}
          className="bg-primary text-primary-foreground hover:bg-primary/90"
        >
          <Save size={16} className="mr-2" />
          {t("usageScript.saveConfig")}
        </Button>
      </div>
    </>
  );

  return (
    <FullScreenPanel
      isOpen={isOpen}
      title={`${t("usageScript.title")} - ${provider.name}`}
      onClose={onClose}
      footer={footer}
    >
      <div className="glass rounded-xl border border-white/10 px-6 py-4 flex items-center justify-between gap-4">
        <p className="text-base font-medium leading-none text-foreground">
          {t("usageScript.enableUsageQuery")}
        </p>
        <Switch
          checked={script.enabled}
          onCheckedChange={handleEnableToggle}
          aria-label={t("usageScript.enableUsageQuery")}
        />
      </div>

      {script.enabled && (
        <div className="space-y-6">
          <div className="space-y-4 glass rounded-xl border border-white/10 p-6">
            <Label className="text-base font-medium">
              {t("usageScript.presetTemplate")}
            </Label>
            <TemplatePicker
              templates={visibleTemplates(provider, isOfficial)}
              selected={template}
              onSelect={handleSelectTemplate}
            />
            <TemplateDetails
              template={template}
              script={script}
              credentials={credentials}
              scriptCredentials={scriptCredentials}
              onCodingPlanProviderChange={(codingPlanProvider) =>
                updateScript({ codingPlanProvider })
              }
            />
            <CredentialFields
              template={template}
              script={script}
              onChange={updateScript}
            />
            <QueryTimingFields script={script} onChange={updateScript} />
          </div>

          {usesScript && (
            <ScriptEditorSection
              code={script.code || ""}
              onChange={(code) => updateScript({ code })}
            />
          )}
        </div>
      )}

      <ConfirmDialog
        isOpen={showUsageConfirm}
        variant="info"
        title={t("confirm.usage.title")}
        message={t("confirm.usage.message")}
        confirmText={t("confirm.usage.confirm")}
        onConfirm={() => void handleUsageConfirm()}
        onCancel={() => setShowUsageConfirm(false)}
      />
    </FullScreenPanel>
  );
}

export default UsageScriptModal;
