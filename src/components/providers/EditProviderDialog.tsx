import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, Save } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useDiscardChangesGuard } from "@/hooks/useDiscardChangesGuard";
import type { Provider } from "@/types";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import { openclawApi, providersApi, vscodeApi, type AppId } from "@/lib/api";

// Additive-mode apps whose provider id is the user-editable provider key.
const PROVIDER_KEY_APPS = new Set<AppId>(["opencode", "openclaw", "hermes"]);

type LiveLoadState = {
  status: "loading" | "ready";
  liveSettings: Record<string, unknown> | null;
};

const LIVE_LOADING: LiveLoadState = { status: "loading", liveSettings: null };

const asLiveObject = (value: unknown): Record<string, unknown> | null =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;

/**
 * Resolve the live config the edit form should start from, or null to use the
 * stored (SSOT) config.
 */
async function loadLiveSettings(
  appId: AppId,
  providerId: string,
  isProxyTakeover: boolean,
): Promise<Record<string, unknown> | null> {
  // 代理接管模式：Live 配置已被代理改写，读取 live 会导致编辑界面展示代理地址/占位符等内容
  // 因此直接回退到 SSOT（数据库）配置，避免用户困惑与误保存
  if (isProxyTakeover) {
    return null;
  }

  // OpenCode uses additive mode - each provider's config is stored independently in DB
  // Reading live config would return the full opencode.json (with $schema, provider, mcp etc.)
  // instead of just the provider fragment, causing incorrect nested structure on save
  if (appId === "opencode") {
    return null;
  }

  if (appId === "openclaw") {
    return asLiveObject(await openclawApi.getLiveProvider(providerId));
  }

  const currentId = await providersApi.getCurrent(appId);
  if (!currentId || currentId !== providerId) {
    return null;
  }
  return asLiveObject(await vscodeApi.getLiveProviderSettings(appId));
}

interface EditProviderDialogProps {
  open: boolean;
  provider: Provider | null;
  onOpenChange: (open: boolean) => void;
  onSubmit: (payload: {
    provider: Provider;
    originalId?: string;
  }) => Promise<void> | void;
  appId: AppId;
  isProxyTakeover?: boolean; // 代理接管模式下不读取 live（避免显示被接管后的代理配置）
}

export function EditProviderDialog({
  open,
  provider,
  onOpenChange,
  onSubmit,
  appId,
  isProxyTakeover = false,
}: EditProviderDialogProps) {
  const { t } = useTranslation();
  const [isFormSubmitting, setIsFormSubmitting] = useState(false);
  const closePanel = useCallback(() => onOpenChange(false), [onOpenChange]);
  const {
    requestClose,
    setDirty,
    confirmDialogProps: discardDialogProps,
  } = useDiscardChangesGuard(closePanel);

  // 默认使用传入的 provider.settingsConfig，若当前编辑对象是"当前生效供应商"，则尝试读取实时配置替换初始值。
  // 表单只在读取结束（无论成功与否）后挂载，保证各表单状态 hook 用最终数据初始化一次，
  // 也不会在用户已开始输入后再被 live 配置重置。
  const [loadState, setLoadState] = useState<LiveLoadState>(LIVE_LOADING);
  const isLiveLoaded = loadState.status === "ready";

  useEffect(() => {
    if (!open || !provider) {
      setLoadState(LIVE_LOADING);
      return;
    }

    // 每次打开只读取一次，防止重复读取覆盖用户编辑
    if (isLiveLoaded) {
      return;
    }

    let cancelled = false;
    loadLiveSettings(appId, provider.id, isProxyTakeover)
      .catch((error: unknown) => {
        // 读取实时配置失败则回退到 SSOT（不打断编辑流程）
        console.warn(
          "[EditProviderDialog] Failed to read live config, using stored config",
          error,
        );
        return null;
      })
      .then((liveSettings) => {
        if (!cancelled) {
          setLoadState({ status: "ready", liveSettings });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [open, provider?.id, appId, isLiveLoaded, isProxyTakeover]); // 只依赖 provider.id，不依赖整个 provider 对象

  const liveSettings = loadState.liveSettings;

  const initialSettingsConfig = useMemo(() => {
    const base = (liveSettings ?? provider?.settingsConfig ?? {}) as Record<
      string,
      unknown
    >;

    // Codex 的 modelCatalog 是 cc-switch 私有字段，SSOT 在数据库。Live 的 config.toml
    // 仅在写入时投影出 model_catalog_json 指针；Codex.app 改写配置、代理接管/恢复周期、
    // 来回切换供应商都可能让 Live 丢失该投影，从而 read_live_settings 反解为空。
    // 若放任 Live 覆盖，编辑界面会显示空映射表，保存后连同数据库里的映射一起清空（数据丢失）。
    // 因此始终以数据库 SSOT 的 modelCatalog 为准，仅在数据库确实没有时才回退到 Live 反解结果。
    if (
      appId === "codex" &&
      liveSettings &&
      provider?.settingsConfig &&
      typeof provider.settingsConfig === "object"
    ) {
      const dbCatalog = (provider.settingsConfig as Record<string, unknown>)
        .modelCatalog;
      if (dbCatalog !== undefined) {
        return { ...base, modelCatalog: dbCatalog };
      }
    }

    return base;
  }, [liveSettings, provider?.settingsConfig, appId]); // 只依赖 settingsConfig，不依赖整个 provider

  // 固定 initialData，防止 provider 对象更新时重置表单
  const initialData = useMemo(() => {
    if (!provider) return null;
    return {
      name: provider.name,
      notes: provider.notes,
      websiteUrl: provider.websiteUrl,
      settingsConfig: initialSettingsConfig,
      category: provider.category,
      meta: provider.meta,
      icon: provider.icon,
      iconColor: provider.iconColor,
    };
  }, [
    open, // 修复：编辑保存后再次打开显示旧数据，依赖 open 确保每次打开时重新读取最新 provider 数据
    provider?.id, // 只依赖 ID，provider 对象更新不会触发重新计算
    provider?.meta, // 供应商元数据变化时重新初始化表单
    initialSettingsConfig,
  ]);

  const handleSubmit = useCallback(
    async (values: ProviderFormValues) => {
      if (!provider) return;

      // 注意：values.settingsConfig 已经是最终的配置字符串
      // ProviderForm 已经为不同的 app 类型（Claude/Codex/Gemini）正确组装了配置
      const parsedConfig = JSON.parse(values.settingsConfig) as Record<
        string,
        unknown
      >;
      const nextProviderId =
        PROVIDER_KEY_APPS.has(appId) && values.providerKey?.trim()
          ? values.providerKey.trim()
          : provider.id;

      const updatedProvider: Provider = {
        ...provider,
        id: nextProviderId,
        name: values.name.trim(),
        notes: values.notes?.trim() || undefined,
        websiteUrl: values.websiteUrl?.trim() || undefined,
        settingsConfig: parsedConfig,
        icon: values.icon?.trim() || undefined,
        iconColor: values.iconColor?.trim() || undefined,
        ...(values.presetCategory ? { category: values.presetCategory } : {}),
        // 保留或更新 meta 字段
        ...(values.meta ? { meta: values.meta } : {}),
      };

      await onSubmit({
        provider: updatedProvider,
        originalId: provider.id,
      });
      onOpenChange(false);
    },
    [appId, onSubmit, onOpenChange, provider],
  );

  if (!provider || !initialData) {
    return null;
  }

  return (
    <>
      <FullScreenPanel
        isOpen={open}
        title={t("provider.editProvider")}
        onClose={requestClose}
        footer={
          <Button
            type="submit"
            form="provider-form"
            disabled={isFormSubmitting || !isLiveLoaded}
            className="bg-primary text-primary-foreground hover:bg-primary/90"
          >
            <Save className="h-4 w-4 mr-2" />
            {t("common.save")}
          </Button>
        }
      >
        {isLiveLoaded ? (
          <ProviderForm
            key={provider.id}
            appId={appId}
            providerId={provider.id}
            submitLabel={t("common.save")}
            onSubmit={handleSubmit}
            onCancel={requestClose}
            onSubmittingChange={setIsFormSubmitting}
            onDirtyChange={setDirty}
            initialData={initialData}
            showButtons={false}
            isProxyTakeover={isProxyTakeover}
          />
        ) : (
          <div
            role="status"
            aria-label={t("common.loading")}
            className="flex items-center justify-center py-16 text-muted-foreground"
          >
            <Loader2 className="h-5 w-5 animate-spin" />
          </div>
        )}
      </FullScreenPanel>
      <ConfirmDialog {...discardDialogProps} />
    </>
  );
}
