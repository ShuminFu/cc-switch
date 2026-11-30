import React, { useState } from "react";
import { Play, Wand2, Save } from "lucide-react";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import type { Plugin } from "prettier";
import type { Provider, UsageScript } from "@/types";
import type { AppId } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { useAcknowledgeFlag } from "@/hooks/useAcknowledgeFlag";
import {
  extractProviderCredentials,
  type ProviderCredentials,
} from "@/utils/providerCredentials";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { UsageCredentialFields } from "./usageScript/UsageCredentialFields";
import { UsageScriptCodeEditor } from "./usageScript/UsageScriptCodeEditor";
import { UsageTemplatePicker } from "./usageScript/UsageTemplatePicker";
import { useUsageScriptTest } from "./usageScript/useUsageScriptTest";
import {
  applyPreset,
  generatePresetTemplates,
  initialTemplate,
  initialUsageScript,
  isNativeTemplate,
  isOfficialSubscriptionProvider,
  validateInterval,
  validateTimeout,
  type FieldValidation,
  type UsageTemplateType,
} from "./usageScript/templates";

interface UsageScriptModalProps {
  provider: Provider;
  appId: AppId;
  isOpen: boolean;
  onClose: () => void;
  onSave: (script: UsageScript) => void;
}

/** Provider API key / base URL, trailing slash trimmed like the backend. */
function providerCredentialsOf(
  provider: Provider,
  appId: AppId,
): ProviderCredentials {
  let raw: ProviderCredentials;
  try {
    raw = extractProviderCredentials(provider, appId);
  } catch {
    raw = { apiKey: undefined, baseUrl: undefined };
  }
  // Mirrors Provider::resolve_usage_credentials so `{{baseUrl}}/path` never
  // produces a double slash, whichever path runs the query.
  return {
    apiKey: raw.apiKey,
    baseUrl:
      typeof raw.baseUrl === "string"
        ? raw.baseUrl.replace(/\/+$/, "")
        : raw.baseUrl,
  };
}

/** Empty number inputs stay empty while typing; blur validates them. */
const numberWhileTyping = (raw: string) =>
  raw === "" ? ("" as unknown as number) : Number(raw);

const UsageScriptModal: React.FC<UsageScriptModalProps> = ({
  provider,
  appId,
  isOpen,
  onClose,
  onSave,
}) => {
  const { t } = useTranslation();
  const { data: settingsData } = useSettingsQuery();
  const [showUsageConfirm, setShowUsageConfirm] = useState(false);

  const presets = generatePresetTemplates(t);
  const providerCredentials = providerCredentialsOf(provider, appId);
  const isOfficialSubscription = isOfficialSubscriptionProvider(
    provider,
    appId,
  );

  const [script, setScript] = useState<UsageScript>(() =>
    initialUsageScript(
      provider,
      providerCredentials.baseUrl,
      isOfficialSubscription,
      presets,
    ),
  );
  const [selectedTemplate, setSelectedTemplate] = useState<string | null>(() =>
    initialTemplate(
      provider,
      providerCredentials.baseUrl,
      isOfficialSubscription,
    ),
  );
  const [showApiKey, setShowApiKey] = useState(false);
  const [approvedHostsText, setApprovedHostsText] = useState(() =>
    (provider.meta?.usage_script?.approvedPrivateHosts ?? []).join(", "),
  );
  const isNative = isNativeTemplate(selectedTemplate);

  const { testing, runTest } = useUsageScriptTest({
    provider,
    appId,
    script,
    selectedTemplate,
    providerCredentials,
  });

  // Values {{apiKey}}/{{baseUrl}} resolve to, like the backend's
  // resolve_script_credentials: an explicit non-empty script value (older
  // configs carry one) wins over the provider credentials.
  const effectiveScriptCredentials = {
    apiKey: script.apiKey?.trim() || providerCredentials.apiKey,
    baseUrl:
      script.baseUrl?.trim().replace(/\/+$/, "") || providerCredentials.baseUrl,
  };

  const reportValidation = ({ value, notices }: FieldValidation) => {
    for (const notice of notices) {
      const message =
        notice.level === "info" ? t(notice.key, { value }) : t(notice.key);
      toast[notice.level](message);
    }
    return value;
  };

  const handleEnableToggle = (checked: boolean) => {
    if (checked && !settingsData?.usageConfirmed) {
      setShowUsageConfirm(true);
    } else {
      setScript({ ...script, enabled: checked });
    }
  };

  const acknowledgeUsage = useAcknowledgeFlag("usageConfirmed");
  const handleUsageConfirm = async () => {
    setShowUsageConfirm(false);
    try {
      await acknowledgeUsage();
    } catch {
      // Not persisted: the consent dialog simply shows again next time.
    }
    setScript({ ...script, enabled: true });
  };

  const handleSave = () => {
    // Native templates have no script to validate.
    if (!isNative) {
      if (script.enabled && !script.code.trim()) {
        toast.error(t("usageScript.scriptEmpty"));
        return;
      }
      if (script.enabled && !script.code.includes("return")) {
        toast.error(t("usageScript.mustHaveReturn"), { duration: 5000 });
        return;
      }
    }
    onSave({
      ...script,
      templateType: selectedTemplate as UsageTemplateType | undefined,
    });
    onClose();
  };

  const handleFormat = async () => {
    try {
      // CCS-529: prettier (~600 KB) is loaded only when formatting.
      const [prettier, parserBabel, pluginEstree] = await Promise.all([
        import("prettier/standalone"),
        import("prettier/parser-babel"),
        import("prettier/plugins/estree"),
      ]);
      const formatted = await prettier.format(script.code, {
        parser: "babel",
        // prettier/plugins/estree ships without a typed default export
        plugins: [parserBabel, pluginEstree as unknown as Plugin],
        semi: true,
        singleQuote: false,
        tabWidth: 2,
        printWidth: 80,
      });
      setScript({ ...script, code: formatted.trim() });
      toast.success(t("usageScript.formatSuccess"), {
        duration: 1000,
        closeButton: true,
      });
    } catch (error: unknown) {
      toast.error(
        `${t("usageScript.formatFailed")}: ${(error instanceof Error && error.message) || t("jsonEditor.invalidJson")}`,
        {
          duration: 3000,
        },
      );
    }
  };

  const handleUsePreset = (presetName: string) => {
    const preset = presets[presetName];
    if (preset === undefined) return;
    setScript(
      applyPreset(script, presetName, preset, providerCredentials.baseUrl),
    );
    setSelectedTemplate(presetName);
  };

  const footer = (
    <>
      <div className="flex gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={runTest}
          disabled={!script.enabled || testing}
        >
          <Play size={14} className="mr-1" />
          {testing ? t("usageScript.testing") : t("usageScript.testScript")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={handleFormat}
          disabled={!script.enabled || isNative}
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
      <div className="glass rounded-xl border border-border/50 px-6 py-4 flex items-center justify-between gap-4">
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
          <div className="space-y-4 glass rounded-xl border border-border/50 p-6">
            <UsageTemplatePicker
              provider={provider}
              presets={presets}
              isOfficialSubscription={isOfficialSubscription}
              selectedTemplate={selectedTemplate}
              onSelectTemplate={handleUsePreset}
              script={script}
              onChange={setScript}
              providerCredentials={providerCredentials}
              effectiveScriptCredentials={effectiveScriptCredentials}
              showSecrets={showApiKey}
              onToggleShowSecrets={() => setShowApiKey(!showApiKey)}
            />

            <UsageCredentialFields
              selectedTemplate={selectedTemplate}
              script={script}
              onChange={setScript}
              showSecrets={showApiKey}
              onToggleShowSecrets={() => setShowApiKey(!showApiKey)}
            />

            {/* Shared options, shown for every template */}
            <div className="grid gap-4 md:grid-cols-2 pt-4 border-t border-border/50">
              <div className="space-y-2">
                <Label htmlFor="usage-timeout">
                  {t("usageScript.timeoutSeconds")}
                </Label>
                <Input
                  id="usage-timeout"
                  type="number"
                  min={0}
                  value={script.timeout ?? 10}
                  onChange={(e) =>
                    setScript({
                      ...script,
                      timeout: numberWhileTyping(e.target.value),
                    })
                  }
                  onBlur={(e) =>
                    setScript({
                      ...script,
                      timeout: reportValidation(
                        validateTimeout(e.target.value),
                      ),
                    })
                  }
                  className="border-border/50"
                />
              </div>

              <div className="space-y-2">
                <Label htmlFor="usage-interval">
                  {t("usageScript.autoIntervalMinutes")}
                </Label>
                <Input
                  id="usage-interval"
                  type="number"
                  min={0}
                  max={1440}
                  value={
                    script.autoQueryInterval ?? script.autoIntervalMinutes ?? 5
                  }
                  onChange={(e) =>
                    setScript({
                      ...script,
                      autoQueryInterval: numberWhileTyping(e.target.value),
                    })
                  }
                  onBlur={(e) =>
                    setScript({
                      ...script,
                      autoQueryInterval: reportValidation(
                        validateInterval(e.target.value),
                      ),
                    })
                  }
                  className="border-border/50"
                />
              </div>
            </div>
          </div>

          {/* CCS-525: deep-link scripts may not reach private networks unless approved */}
          {script.origin === "deeplink" && (
            <div
              className="space-y-2 rounded-xl border border-amber-300 bg-amber-50 p-4 text-sm text-amber-900 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-100"
              data-testid="usage-private-network"
            >
              <p>{t("usageScript.privateNetwork.notice")}</p>
              <Label htmlFor="usage-approved-private-hosts">
                {t("usageScript.privateNetwork.approvedHosts")}
              </Label>
              <Input
                id="usage-approved-private-hosts"
                value={approvedHostsText}
                onChange={(e) => {
                  setApprovedHostsText(e.target.value);
                  setScript({
                    ...script,
                    approvedPrivateHosts: e.target.value
                      .split(",")
                      .map((h) => h.trim())
                      .filter(Boolean),
                  });
                }}
                placeholder="192.168.1.10, nas.local"
                autoComplete="off"
              />
            </div>
          )}

          <UsageScriptCodeEditor
            code={script.code}
            onCodeChange={(value) =>
              setScript((prev) => ({ ...prev, code: value }))
            }
            isNative={isNative}
          />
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
};

export default UsageScriptModal;
