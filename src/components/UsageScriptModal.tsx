import React, { useState } from "react";
import { Play, Wand2, Save, AlertCircle } from "lucide-react";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Provider, UsageScript, createUsageScript } from "@/types";
import { settingsApi, type AppId } from "@/lib/api";
import { getAppTraits } from "@/config/appTraits";
import { useSettingsQuery } from "@/lib/query";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { TEMPLATE_TYPES, PROVIDER_TYPES } from "@/config/constants";
import { detectCodingPlanProvider } from "@/config/codingPlanProviders";
import { queryKeys } from "@/lib/query/keys";
import {
  generatePresetTemplates,
  detectBalanceProvider,
  isOfficialSubscriptionProvider,
  NATIVE_USAGE_TEMPLATES,
} from "@/components/usageScript/usageTemplates";
import { extractProviderCredentials } from "@/components/usageScript/extractProviderCredentials";
import { runUsageTest } from "@/components/usageScript/testStrategies";
import { applyTemplateToScript } from "@/components/usageScript/applyTemplate";
import { UsageTemplateSection } from "@/components/usageScript/UsageTemplateSection";
import { UsageCredentialFields } from "@/components/usageScript/UsageCredentialFields";
import { UsageTimingFields } from "@/components/usageScript/UsageTimingFields";
import { UsageScriptEditor } from "@/components/usageScript/UsageScriptEditor";
import { logger } from "@/lib/log";
import { useCodexTomlFields } from "@/hooks/useCodexToml";
import type { CodexTomlFields } from "@/lib/api/codexToml";

interface UsageScriptModalProps {
  provider: Provider;
  appId: AppId;
  isOpen: boolean;
  onClose: () => void;
  onSave: (script: UsageScript) => void;
}

/**
 * REF-17: a Codex provider's credentials partly live in its config.toml,
 * which the backend reads. The modal's initial state depends on them, so it
 * mounts once that read is done (or failed).
 */
const UsageScriptModal: React.FC<UsageScriptModalProps> = (props) => {
  const configText = asCodexConfigText(props.appId, props.provider);
  const { fields, fieldsText, error } = useCodexTomlFields(configText);
  if (configText !== undefined && fieldsText !== configText && !error) {
    return null;
  }
  return (
    <UsageScriptModalContent
      {...props}
      codexFields={fieldsText === configText ? fields : undefined}
    />
  );
};

function asCodexConfigText(appId: AppId, provider: Provider) {
  const config = (provider.settingsConfig as { config?: unknown } | undefined)
    ?.config;
  return getAppTraits(appId).configToml && typeof config === "string"
    ? config
    : undefined;
}

const UsageScriptModalContent: React.FC<
  UsageScriptModalProps & { codexFields: CodexTomlFields | undefined }
> = ({ provider, appId, isOpen, onClose, onSave, codexFields }) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settingsData } = useSettingsQuery();
  const [showUsageConfirm, setShowUsageConfirm] = useState(false);

  // 生成带国际化的预设模板
  const PRESET_TEMPLATES = generatePresetTemplates(t);

  const providerCredentials = extractProviderCredentials(
    appId,
    provider,
    codexFields,
  );
  const isOfficialSubscription = isOfficialSubscriptionProvider(
    provider,
    appId,
    codexFields,
  );

  const [script, setScript] = useState<UsageScript>(() => {
    const savedScript = provider.meta?.usage_script;
    if (savedScript) {
      const normalizedScript = createUsageScript(savedScript);
      if (
        isOfficialSubscription &&
        normalizedScript.templateType !== TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION
      ) {
        return createUsageScript();
      }
      // 已有配置：如果是 coding_plan 但没有 codingPlanProvider，自动检测填充
      if (
        normalizedScript.templateType === TEMPLATE_TYPES.TOKEN_PLAN &&
        !normalizedScript.codingPlanProvider
      ) {
        return {
          ...normalizedScript,
          codingPlanProvider:
            detectCodingPlanProvider(providerCredentials.baseUrl) || "kimi",
        };
      }
      return normalizedScript;
    }

    const autoDetected = detectCodingPlanProvider(providerCredentials.baseUrl);
    if (autoDetected) {
      return createUsageScript({ codingPlanProvider: autoDetected });
    }

    if (detectBalanceProvider(providerCredentials.baseUrl)) {
      return createUsageScript();
    }

    if (isOfficialSubscription) {
      return createUsageScript();
    }

    return createUsageScript({
      code: PRESET_TEMPLATES[TEMPLATE_TYPES.GENERAL],
    });
  });

  const [testing, setTesting] = useState(false);
  // FEAT-09：最近一次测试的耗时，帮助用户判断脚本 / 接口是否过慢
  const [lastTestMs, setLastTestMs] = useState<number | null>(null);
  // FEAT-09：测试 / 校验失败信息直接显示在弹窗内（toast 会消失）
  const [testError, setTestError] = useState<string | null>(null);

  // {{apiKey}}/{{baseUrl}} 实际注入值，镜像后端 resolve_script_credentials 的
  // 优先级：脚本配置中的显式非空值优先（旧配置可能携带），否则回退供应商凭据。
  const effectiveScriptCredentials = {
    apiKey: script.apiKey?.trim() || providerCredentials.apiKey,
    baseUrl:
      script.baseUrl?.trim().replace(/\/+$/, "") || providerCredentials.baseUrl,
  };

  const [selectedTemplate, setSelectedTemplate] = useState<string | null>(
    () => {
      const existingScript = provider.meta?.usage_script;
      // Copilot 供应商默认使用 Copilot 模板
      if (provider.meta?.providerType === PROVIDER_TYPES.GITHUB_COPILOT) {
        return TEMPLATE_TYPES.GITHUB_COPILOT;
      }
      // 优先使用保存的 templateType
      if (
        existingScript?.templateType &&
        (!isOfficialSubscription ||
          existingScript.templateType === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION)
      ) {
        return existingScript.templateType as string;
      }
      // 官方 CLI/OAuth 供应商默认使用官方订阅额度模板，但开关默认关闭
      if (isOfficialSubscription) {
        return TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
      }
      // 向后兼容：根据字段推断模板类型
      // 检测 NEW_API 模板（有 accessToken 或 userId）
      if (existingScript?.accessToken || existingScript?.userId) {
        return TEMPLATE_TYPES.NEW_API;
      }
      // 检测 GENERAL 模板（有 apiKey 或 baseUrl）
      if (existingScript?.apiKey || existingScript?.baseUrl) {
        return TEMPLATE_TYPES.GENERAL;
      }
      // 新配置：如果 URL 匹配 Coding Plan 供应商，自动选择 Coding Plan 模板
      if (detectCodingPlanProvider(providerCredentials.baseUrl)) {
        return TEMPLATE_TYPES.TOKEN_PLAN;
      }
      // 新配置：如果 URL 匹配官方余额查询供应商，自动选择 Balance 模板
      if (detectBalanceProvider(providerCredentials.baseUrl)) {
        return TEMPLATE_TYPES.BALANCE;
      }
      // 默认使用 GENERAL（与默认代码模板一致）
      return TEMPLATE_TYPES.GENERAL;
    },
  );

  const handleEnableToggle = (checked: boolean) => {
    if (checked && !settingsData?.usageConfirmed) {
      setShowUsageConfirm(true);
    } else {
      setScript({ ...script, enabled: checked });
    }
  };

  const handleUsageConfirm = async () => {
    setShowUsageConfirm(false);
    try {
      await settingsApi.patch({ usageConfirmed: true });
      await queryClient.invalidateQueries({ queryKey: queryKeys.settings });
    } catch (error) {
      logger.error("Failed to save usage confirmed:", error);
    }
    setScript({ ...script, enabled: true });
  };

  const handleSave = () => {
    // 专用模板不需要脚本验证
    if (!NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "")) {
      if (script.enabled && !script.code.trim()) {
        setTestError(t("usageScript.scriptEmpty"));
        toast.error(t("usageScript.scriptEmpty"));
        return;
      }
      if (script.enabled && !script.code.includes("return")) {
        setTestError(t("usageScript.mustHaveReturn"));
        toast.error(t("usageScript.mustHaveReturn"), { duration: 5000 });
        return;
      }
    }
    // 保存时记录当前选择的模板类型
    const scriptWithTemplate = {
      ...script,
      // FEAT-09：用户在编辑器中审阅并保存后即视为可信
      untrusted: undefined,
      templateType: selectedTemplate as
        | "custom"
        | "general"
        | "newapi"
        | "github_copilot"
        | "token_plan"
        | "balance"
        | "official_subscription"
        | undefined,
    };
    onSave(scriptWithTemplate);
    onClose();
  };

  const handleTest = async () => {
    setTesting(true);
    setTestError(null);
    const startedAt = performance.now();
    const fail = (detail: string) => {
      const message = `${t("usageScript.testFailed")}: ${detail}`;
      // FEAT-09: keep the error visible in the modal, not only as a toast
      setTestError(message);
      toast.error(message, { duration: 5000 });
    };
    try {
      const outcome = await runUsageTest({
        t,
        provider,
        appId,
        script,
        selectedTemplate,
        providerCredentials,
      });
      if (outcome.ok) {
        toast.success(`${t("usageScript.testSuccess")}${outcome.summary}`, {
          duration: 3000,
          closeButton: true,
        });
        if (outcome.cache) {
          queryClient.setQueryData(outcome.cache.key, outcome.cache.data);
        }
      } else {
        fail(outcome.error);
      }
    } catch (error: unknown) {
      // 后端命令 Err(String) 时 invoke 以裸字符串 reject（如瞬时网络失败），
      // 直接读 .message 会得到 undefined。
      fail(extractErrorMessage(error) || t("common.unknown"));
    } finally {
      setLastTestMs(Math.round(performance.now() - startedAt));
      setTesting(false);
    }
  };

  const handleFormat = async () => {
    try {
      // PERF-02：Prettier + babel 解析器体积超过 1MB，只在用户点击「格式化」时按需加载
      const [prettier, parserBabel, pluginEstree] = await Promise.all([
        import("prettier/standalone"),
        import("prettier/plugins/babel"),
        import("prettier/plugins/estree"),
      ]);
      const formatted = await prettier.format(script.code, {
        parser: "babel",
        plugins: [parserBabel, pluginEstree.default ?? pluginEstree],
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
    const preset = PRESET_TEMPLATES[presetName];
    if (preset === undefined) return;
    setScript(
      applyTemplateToScript(
        script,
        presetName,
        preset,
        providerCredentials.baseUrl,
      ),
    );
    setSelectedTemplate(presetName);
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
          disabled={
            !script.enabled ||
            NATIVE_USAGE_TEMPLATES.has(selectedTemplate || "")
          }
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
      {provider.meta?.usage_script?.untrusted && (
        <div className="rounded-xl border border-yellow-500/50 bg-yellow-500/10 px-6 py-3 text-sm text-yellow-700 dark:text-yellow-300">
          {t("usageScript.untrustedNotice")}
        </div>
      )}
      {lastTestMs !== null && (
        <p
          className="px-1 text-xs text-muted-foreground"
          data-testid="usage-test-duration"
        >
          {t("usageScript.lastTestDuration", { ms: lastTestMs })}
        </p>
      )}
      {testError && (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-xl border border-red-500/50 bg-red-500/10 px-6 py-3 text-sm text-red-700 dark:text-red-300"
        >
          <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
          <span className="whitespace-pre-wrap break-words">{testError}</span>
        </div>
      )}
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
          {/* 预设模板选择 */}
          <div className="space-y-4 glass rounded-xl border border-white/10 p-6">
            <UsageTemplateSection
              provider={provider}
              isOfficialSubscription={isOfficialSubscription}
              templateNames={Object.keys(PRESET_TEMPLATES)}
              selectedTemplate={selectedTemplate}
              onSelectTemplate={handleUsePreset}
              script={script}
              setScript={setScript}
              providerCredentials={providerCredentials}
              effectiveScriptCredentials={effectiveScriptCredentials}
            />
            <UsageCredentialFields
              selectedTemplate={selectedTemplate}
              script={script}
              setScript={setScript}
            />
            <UsageTimingFields script={script} setScript={setScript} />
          </div>

          <UsageScriptEditor
            selectedTemplate={selectedTemplate}
            script={script}
            setScript={setScript}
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
