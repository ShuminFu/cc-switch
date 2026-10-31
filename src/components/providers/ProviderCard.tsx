import { memo, useMemo, useState, useEffect } from "react";
import {
  AlertTriangle,
  GripVertical,
  ChevronDown,
  ChevronUp,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import type {
  DraggableAttributes,
  DraggableSyntheticListeners,
} from "@dnd-kit/core";
import type { OpenClawProviderConfig, Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { authApi } from "@/lib/api";
import { cn } from "@/lib/utils";
import { ProviderActions } from "@/components/providers/ProviderActions";
import {
  LiveWritePreviewDialog,
  supportsLivePreview,
} from "@/components/providers/LiveWritePreviewDialog";
import { ProviderIcon } from "@/components/ProviderIcon";
import UsageFooter from "@/components/UsageFooter";
import SubscriptionQuotaFooter from "@/components/SubscriptionQuotaFooter";
import CopilotQuotaFooter from "@/components/CopilotQuotaFooter";
import CodexOauthQuotaFooter from "@/components/CodexOauthQuotaFooter";
import XaiOauthQuotaFooter from "@/components/XaiOauthQuotaFooter";
import { PROVIDER_TYPES, TEMPLATE_TYPES } from "@/config/constants";
import { isHermesReadOnlyProvider } from "@/config/hermesProviderPresets";
import { ProviderHealthBadge } from "@/components/providers/ProviderHealthBadge";
import { FailoverPriorityBadge } from "@/components/providers/FailoverPriorityBadge";
import { BudgetLimitBadge } from "@/components/usage/BudgetLimitBadge";
import {
  getProviderCodec,
  getProviderEndpoint,
  getProviderModels,
} from "@/lib/providerCodecs";
import { resolveManagedAccountId } from "@/lib/authBinding";
import {
  resolveCodexOfficialIdentity,
  supportsOfficialProxyTakeover,
  providerNeedsRouting,
} from "@/utils/providerCapabilities";
import type { ProviderHealth } from "@/types/proxy";
import { useProviderUsage } from "@/lib/query/queries";
import { resolveProviderIcon } from "@/utils/providerIcon";
import { ProviderStatusBadge } from "@/components/providers/ProviderStatusBadge";
import { queryKeys } from "@/lib/query/keys";
import { buildProviderDeeplink } from "@/lib/deeplinkBuilder";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";
import { toast } from "sonner";

interface DragHandleProps {
  attributes: DraggableAttributes;
  listeners: DraggableSyntheticListeners;
  isDragging: boolean;
}

interface ProviderCardProps {
  provider: Provider;
  isCurrent: boolean;
  appId: AppId;
  isInConfig?: boolean; // OpenCode: 是否已添加到 opencode.json
  /** Live config ids are still loading, so `isInConfig` is not known yet. */
  isConfigStatusLoading?: boolean;
  isOmo?: boolean;
  isOmoSlim?: boolean;
  onSwitch: (provider: Provider) => void;
  onEdit: (provider: Provider) => void;
  onDelete: (provider: Provider) => void;
  onRemoveFromConfig?: (provider: Provider) => void;
  onDisableOmo?: () => void;
  onDisableOmoSlim?: () => void;
  onConfigureUsage: (provider: Provider) => void;
  onOpenWebsite: (url: string) => void;
  onDuplicate: (provider: Provider) => void;
  onTest?: (provider: Provider) => void;
  onOpenTerminal?: (provider: Provider) => void;
  isTesting?: boolean;
  isActionPending?: boolean;
  isProxyRunning: boolean;
  isProxyTakeover?: boolean; // 代理接管模式（Live配置已被接管，切换为热切换）
  dragHandleProps?: DragHandleProps;
  isAutoFailoverEnabled?: boolean; // 是否开启自动故障转移
  failoverPriority?: number; // 故障转移优先级（1 = P1, 2 = P2, ...）
  isInFailoverQueue?: boolean; // 是否在故障转移队列中
  /** Health of this provider, from the list's batched query (FE-ARCH-09). */
  health?: ProviderHealth;
  onToggleFailover?: (enabled: boolean) => void; // 切换故障转移队列
  activeProviderId?: string; // 代理当前实际使用的供应商 ID（用于故障转移模式下标注绿色边框）
  // OpenClaw: default model
  isDefaultModel?: boolean;
  isRemovalProtected?: boolean;
  isStateChangeProtected?: boolean;
  onSetAsDefault?: (modelId?: string) => void;
}

/** 判断是否为官方供应商（无自定义 base URL / API key，直连官方 API） */
function isOfficialProvider(provider: Provider, appId: AppId): boolean {
  if (provider.category === "official") {
    return true;
  }
  return getProviderCodec(appId).isOfficial(provider.settingsConfig);
}

/**
 * Endpoint line of a card: the website URL when set, otherwise the upstream
 * endpoint from the app's codec, so OpenCode/OpenClaw/Hermes/Grok Build cards
 * no longer fall back to "not configured" (FE-PROV-09). Notes are rendered on
 * their own line instead of replacing the endpoint.
 */
export const getProviderCardUrl = (
  provider: Provider,
  appId: AppId,
): string | undefined =>
  provider.websiteUrl?.trim() ||
  getProviderEndpoint(appId, provider) ||
  undefined;

function ProviderCardImpl({
  provider,
  isCurrent,
  appId,
  isInConfig = true,
  isConfigStatusLoading = false,
  isOmo = false,
  isOmoSlim = false,
  onSwitch,
  onEdit,
  onDelete,
  onRemoveFromConfig,
  onDisableOmo,
  onDisableOmoSlim,
  onConfigureUsage,
  onOpenWebsite,
  onDuplicate,
  onTest,
  onOpenTerminal,
  isTesting,
  isActionPending,
  isProxyRunning,
  isProxyTakeover = false,
  dragHandleProps,
  isAutoFailoverEnabled = false,
  failoverPriority,
  isInFailoverQueue = false,
  health,
  onToggleFailover,
  activeProviderId,
  // OpenClaw: default model
  isDefaultModel,
  isRemovalProtected,
  isStateChangeProtected,
  onSetAsDefault,
}: ProviderCardProps) {
  const { t } = useTranslation();
  const codexOfficialIdentity = resolveCodexOfficialIdentity(appId, provider);
  const managedCodexAccountId = resolveManagedAccountId(
    provider.meta,
    "codex_oauth",
  )?.trim();
  const {
    data: codexAuthStatus,
    isSuccess: isCodexAuthStatusSuccess,
    isError: isCodexAuthStatusError,
  } = useQuery({
    queryKey: queryKeys.managedAuth.status("codex_oauth"),
    queryFn: () => authApi.authGetStatus("codex_oauth"),
    enabled:
      codexOfficialIdentity === "managed_account" &&
      Boolean(managedCodexAccountId),
    staleTime: 30_000,
  });
  const managedCodexAccount = codexAuthStatus?.accounts.find(
    (account) => account.id === managedCodexAccountId,
  );
  const manualNote = provider.notes?.trim() || undefined;
  const providerNameIncludesAccountLogin = Boolean(
    managedCodexAccount?.login &&
      (provider.name.trim() === managedCodexAccount.login ||
        provider.name.trim() ===
          `OpenAI Official (${managedCodexAccount.login})`),
  );

  // OMO and OMO Slim share the same card behavior
  const isAnyOmo = isOmo || isOmoSlim;
  const handleDisableAnyOmo = isOmoSlim ? onDisableOmoSlim : onDisableOmo;
  const isAdditiveMode = (appId === "opencode" && !isAnyOmo) || appId === "pi";

  const fallbackUrlText = t("provider.notConfigured", {
    defaultValue: "Not configured for official website",
  });

  const providerUrl = useMemo(
    () => getProviderCardUrl(provider, appId),
    [provider, appId],
  );
  const displayUrl = providerUrl ?? fallbackUrlText;
  const isClickableUrl = Boolean(providerUrl);
  const notes = provider.notes?.trim();
  // Primary model chip; all configured models in the tooltip (FE-PROV-54).
  const models = useMemo(
    () => getProviderModels(appId, provider),
    [appId, provider],
  );

  const openclawDefaultModelOptions = useMemo(() => {
    if (appId !== "openclaw") return [];
    const config = provider.settingsConfig as OpenClawProviderConfig;
    if (!Array.isArray(config?.models)) return [];
    return config.models
      .filter((model) => typeof model.id === "string" && model.id.trim())
      .map((model) => ({ id: model.id, name: model.name }));
  }, [appId, provider.settingsConfig]);

  const isBoundCodexOfficial = codexOfficialIdentity === "managed_account";
  const usageEnabled =
    provider.meta?.usage_script?.enabled ?? isBoundCodexOfficial;
  const isOfficial = isOfficialProvider(provider, appId);
  const supportsOfficialSubscription =
    isOfficial && ["claude", "codex", "gemini", "grokbuild"].includes(appId);
  const isOfficialSubscriptionUsage =
    provider.meta?.usage_script?.templateType ===
    TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION;
  const officialSubscriptionEnabled =
    supportsOfficialSubscription && usageEnabled && isOfficialSubscriptionUsage;
  // 官方判定只认显式 category === "official"（SSOT），不回退 isOfficial 的空字段启发式。
  // 理由（此判定曾在「纯 category ↔ category+isOfficial 回退」间反复，结论钉死于此）：
  //  1) 封号保护是高代价决策，不该建立在「base_url/key 缺失」这种脆弱信号上——它无法区分
  //     「想直连官方」与「自定义但还没填完」，两者都表现为字段为空，必然误伤后者。
  //  2) 启发式在 UI 多拦的部分，执行层 useProviderActions.ts 也只认 category === "official"、
  //     并不兑现（绕过 UI 即可切换）→ 属虚保护，却以误伤 category 缺失的自定义供应商为代价。
  //  3) 预设导入的官方一定带 category="official"，category 缺失的「真官方」现实中≈不存在。
  // 真官方就该有显式 category；手动新建官方应引导标注，而不是靠空字段猜。
  const supportsOfficialRouting = supportsOfficialProxyTakeover(
    appId,
    provider,
  );
  const isOfficialBlockedByProxy =
    isProxyTakeover &&
    provider.category === "official" &&
    !supportsOfficialRouting;
  const isCopilot =
    provider.meta?.providerType === PROVIDER_TYPES.GITHUB_COPILOT ||
    provider.meta?.usage_script?.templateType === "github_copilot";
  // Hermes v12+ overlay entries live under the `providers:` dict and are
  // read-only here — writes have to go through Hermes Web UI.
  const isHermesReadOnly =
    appId === "hermes" && isHermesReadOnlyProvider(provider.settingsConfig);
  const isCodexOauth =
    appId === "codex"
      ? isBoundCodexOfficial
      : provider.meta?.providerType === PROVIDER_TYPES.CODEX_OAUTH;
  // xAI OAuth (SuperGrok 反代)：额度经自管 OAuth token 自动显示，与 codex_oauth 同构
  const isXaiOauth = provider.meta?.providerType === PROVIDER_TYPES.XAI_OAUTH;
  // 统一权威谓词（详见 providerNeedsRouting）：以 providerType 为准，不受
  // apiFormat 被改动/缺省影响。此 badge 仅在 Codex 视图渲染，故加 appId 守卫。
  const codexNeedsRouting =
    appId === "codex" && providerNeedsRouting(appId, provider);
  // One usage observer per card, shared with UsageFooter (PERF-47).
  // Additive apps auto-query by isInConfig, the others by isCurrent.
  const usageQuery = useProviderUsage(provider, appId, {
    isCurrent,
    isInConfig,
    enabled: usageEnabled && !isOfficial && !isOfficialSubscriptionUsage,
  });
  const usage = usageQuery.data;

  const isTokenPlan =
    provider.meta?.usage_script?.templateType === "token_plan";
  const hasMultiplePlans =
    usage?.success && usage.data && usage.data.length > 1 && !isTokenPlan;

  const [isExpanded, setIsExpanded] = useState(false);

  useEffect(() => {
    if (hasMultiplePlans) {
      setIsExpanded(true);
    }
  }, [hasMultiplePlans]);

  // "Preview changes" before a switch: only apps with a live-write planner,
  // and only when the switch would actually write (not the current one).
  const [previewOpen, setPreviewOpen] = useState(false);
  const canPreview = supportsLivePreview(appId) && !isCurrent;

  // Share links go through the deep-link importer, which creates Claude,
  // Codex and Gemini providers (FE-PROV-55).
  const canShare =
    !isAnyOmo &&
    (appId === "claude" || appId === "codex" || appId === "gemini");
  const handleShare = async () => {
    try {
      await copyText(buildProviderDeeplink(provider, appId));
      toast.success(
        t("provider.shareLinkCopied", {
          defaultValue: "Share link copied (API key not included)",
        }),
      );
    } catch (error) {
      toast.error(
        t("provider.shareLinkCopyFailed", {
          defaultValue: "Failed to copy the share link: {{error}}",
          error: extractErrorMessage(error),
        }),
      );
    }
  };

  const handleOpenWebsite = () => {
    if (!isClickableUrl) {
      return;
    }
    onOpenWebsite(displayUrl);
  };

  // 判断是否是"当前使用中"的供应商
  // - OMO/OMO Slim 供应商：使用 isCurrent
  // - OpenClaw：使用默认模型归属的 provider 作为当前项（蓝色边框）
  // - OpenCode（非 OMO）：不存在"当前"概念，返回 false
  // - 故障转移模式：代理实际使用的供应商（activeProviderId）
  // - 普通模式：isCurrent
  const isActiveProvider = isAnyOmo
    ? isCurrent
    : appId === "openclaw"
      ? Boolean(isDefaultModel)
      : appId === "opencode" || appId === "pi"
        ? false
        : isAutoFailoverEnabled
          ? activeProviderId === provider.id
          : isCurrent;

  const shouldUseGreen = !isAnyOmo && isProxyTakeover && isActiveProvider;
  const hasPersistentConfigHighlight = isAdditiveMode && isInConfig;
  const shouldUseBlue =
    (isAnyOmo && isActiveProvider) ||
    (!isAnyOmo &&
      !isProxyTakeover &&
      (isActiveProvider || hasPersistentConfigHighlight));
  const hasStateHighlight = shouldUseGreen || shouldUseBlue;

  return (
    <div
      className={cn(
        "relative overflow-hidden rounded-xl border border-border p-4 transition-all duration-300",
        "bg-card text-card-foreground group",
        isAutoFailoverEnabled || isProxyTakeover
          ? "hover:border-emerald-500/50"
          : "hover:border-border-active",
        shouldUseGreen &&
          "border-emerald-500/60 shadow-sm shadow-emerald-500/10",
        shouldUseBlue && "border-blue-500/60 shadow-sm shadow-blue-500/10",
        !hasStateHighlight && "hover:shadow-sm",
        dragHandleProps?.isDragging &&
          "cursor-grabbing border-primary shadow-lg scale-105 z-10",
      )}
    >
      <div
        className={cn(
          "absolute inset-0 bg-gradient-to-r to-transparent transition-opacity duration-500 pointer-events-none",
          shouldUseGreen && "from-emerald-500/10",
          shouldUseBlue && "from-blue-500/10",
          !hasStateHighlight && "from-primary/10",
          hasStateHighlight ? "opacity-100" : "opacity-0",
        )}
      />
      <div className="relative flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {dragHandleProps && (
            <button
              type="button"
              className={cn(
                "-ml-1.5 flex-shrink-0 cursor-grab active:cursor-grabbing p-1.5",
                "text-muted-foreground/50 hover:text-muted-foreground transition-colors",
                dragHandleProps.isDragging && "cursor-grabbing",
              )}
              aria-label={t("provider.dragHandle")}
              {...dragHandleProps.attributes}
              {...dragHandleProps.listeners}
            >
              <GripVertical className="h-4 w-4" />
            </button>
          )}

          <div className="h-8 w-8 flex-shrink-0 rounded-lg bg-muted flex items-center justify-center border border-border group-hover:scale-105 transition-transform duration-300">
            <ProviderIcon
              icon={resolveProviderIcon(
                appId,
                provider.icon,
                provider.iconColor,
              )}
              name={provider.name}
              color={provider.iconColor}
              size={20}
            />
          </div>

          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-2 min-h-7">
              <h3
                className={cn(
                  "text-base font-semibold leading-none",
                  codexOfficialIdentity && "min-w-0 flex-1 truncate",
                )}
                title={codexOfficialIdentity ? provider.name : undefined}
              >
                {provider.name}
              </h3>

              {isOmo && (
                <span className="inline-flex items-center rounded-md bg-violet-100 px-1.5 py-0.5 text-[10px] font-semibold text-violet-700 dark:bg-violet-900/40 dark:text-violet-300">
                  OMO
                </span>
              )}

              {isOmoSlim && (
                <span className="inline-flex items-center rounded-md bg-indigo-100 px-1.5 py-0.5 text-[10px] font-semibold text-indigo-700 dark:bg-indigo-900/40 dark:text-indigo-300">
                  Slim
                </span>
              )}

              {appId === "claude-desktop" &&
                providerNeedsRouting(appId, provider) && (
                  <ProviderStatusBadge
                    tone="info"
                    label={t("provider.needsRouting", {
                      defaultValue: "Needs Routing",
                    })}
                  />
                )}

              {appId === "claude" && providerNeedsRouting(appId, provider) && (
                <ProviderStatusBadge
                  tone="info"
                  label={t("provider.needsRouting", {
                    defaultValue: "Needs Routing",
                  })}
                />
              )}

              {codexNeedsRouting && (
                <ProviderStatusBadge
                  tone="info"
                  label={t("provider.needsRouting", {
                    defaultValue: "Needs Routing",
                  })}
                />
              )}

              {appId === "claude" && provider.category === "official" && (
                <ProviderStatusBadge
                  label={t("provider.noRoutingSupport", {
                    defaultValue: "No Routing Support",
                  })}
                />
              )}

              {isProxyRunning &&
                !supportsOfficialRouting &&
                isInFailoverQueue &&
                health && (
                  <ProviderHealthBadge
                    consecutiveFailures={health.consecutive_failures}
                    isHealthy={health.is_healthy}
                  />
                )}

              {isAutoFailoverEnabled &&
                !supportsOfficialRouting &&
                isInFailoverQueue &&
                failoverPriority && (
                  <FailoverPriorityBadge priority={failoverPriority} />
                )}

              <BudgetLimitBadge provider={provider} appId={appId} />

              {isHermesReadOnly && (
                <span
                  className="inline-flex items-center rounded-md bg-slate-200 px-1.5 py-0.5 text-[10px] font-semibold text-slate-700 dark:bg-slate-700/60 dark:text-slate-200"
                  title={t("provider.managedByHermesHint", {
                    defaultValue:
                      "Defined in Hermes' providers: dict. Edit or remove it via Hermes Web UI.",
                  })}
                >
                  {t("provider.managedByHermes", {
                    defaultValue: "Hermes Managed",
                  })}
                </span>
              )}
            </div>

            {codexOfficialIdentity && codexOfficialIdentity !== "api_key" ? (
              <div className="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
                {codexOfficialIdentity === "native_login" ? (
                  <span className="min-w-0 truncate" title={manualNote}>
                    {manualNote ??
                      t("codex.followCodexLoginDescription", {
                        defaultValue:
                          "The account changes with the current Codex CLI login",
                      })}
                  </span>
                ) : managedCodexAccount ? (
                  <>
                    <span
                      className="min-w-0 truncate"
                      title={manualNote ?? managedCodexAccount.login}
                    >
                      {manualNote ??
                        (providerNameIncludesAccountLogin
                          ? t("codex.openAiAccount", {
                              defaultValue: "OpenAI account",
                            })
                          : managedCodexAccount.login)}
                    </span>
                    {managedCodexAccount.reauth_required && (
                      <span className="inline-flex shrink-0 items-center gap-1 text-amber-700 dark:text-amber-300">
                        <AlertTriangle className="h-3.5 w-3.5" />
                        {t("codexOauth.reauthBadge", "需要重新登录")}
                      </span>
                    )}
                  </>
                ) : isCodexAuthStatusError ? (
                  <span className="inline-flex min-w-0 items-center gap-1 text-amber-700 dark:text-amber-300">
                    <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">
                      {t("codex.accountStatusUnavailable", {
                        defaultValue: "Unable to load account details",
                      })}
                    </span>
                  </span>
                ) : isCodexAuthStatusSuccess ? (
                  <>
                    <span className="inline-flex min-w-0 items-center gap-1 text-sm text-amber-700 dark:text-amber-300">
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                      <span className="truncate">
                        {t("codex.boundAccountUnavailable", {
                          defaultValue: "The linked account is unavailable",
                        })}
                      </span>
                    </span>
                    <button
                      type="button"
                      className="shrink-0 text-sm font-medium text-primary hover:underline"
                      onClick={() => onEdit(provider)}
                    >
                      {t("codex.chooseAccount", {
                        defaultValue: "Choose account",
                      })}
                    </button>
                  </>
                ) : (
                  <span className="min-w-0 truncate">
                    {t("codex.accountLoading", {
                      defaultValue: "Loading account…",
                    })}
                  </span>
                )}
              </div>
            ) : displayUrl ? (
              <button
                type="button"
                onClick={handleOpenWebsite}
                className={cn(
                  "inline-flex max-w-full items-center overflow-hidden text-left text-sm",
                  isClickableUrl
                    ? "text-blue-500 transition-colors hover:underline dark:text-blue-400 cursor-pointer"
                    : "text-muted-foreground cursor-default",
                )}
                title={displayUrl}
                disabled={!isClickableUrl}
              >
                <span className="min-w-0 truncate">{displayUrl}</span>
              </button>
            ) : null}
            {models.length > 0 && (
              <span
                className="inline-flex max-w-full items-center truncate rounded bg-muted px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground"
                title={models.join("\n")}
                data-testid="provider-model-chip"
              >
                {models[0]}
                {models.length > 1 ? ` +${models.length - 1}` : ""}
              </span>
            )}
            {/* The Codex official identity slot already shows the note. */}
            {notes &&
              !(
                codexOfficialIdentity && codexOfficialIdentity !== "api_key"
              ) && (
                <p
                  className="truncate text-xs text-muted-foreground"
                  title={notes}
                >
                  {notes}
                </p>
              )}
          </div>
        </div>

        <div className="flex items-center ml-auto min-w-0 gap-3">
          <div className="ml-auto">
            <div className="flex items-center gap-1">
              {isCopilot ? (
                <CopilotQuotaFooter
                  meta={provider.meta}
                  inline={true}
                  isCurrent={isCurrent}
                />
              ) : isCodexOauth ? (
                !isBoundCodexOfficial || usageEnabled ? (
                  <CodexOauthQuotaFooter
                    meta={provider.meta}
                    inline={true}
                    isCurrent={isCurrent}
                    autoQueryInterval={
                      isBoundCodexOfficial
                        ? (provider.meta?.usage_script?.autoQueryInterval ?? 5)
                        : undefined
                    }
                  />
                ) : null
              ) : isXaiOauth ? (
                <XaiOauthQuotaFooter
                  meta={provider.meta}
                  inline={true}
                  isCurrent={isCurrent}
                />
              ) : isOfficial ? (
                officialSubscriptionEnabled ? (
                  <SubscriptionQuotaFooter
                    appId={appId}
                    inline={true}
                    isCurrent={isCurrent}
                    autoQueryInterval={
                      provider.meta?.usage_script?.autoQueryInterval ?? 0
                    }
                  />
                ) : null
              ) : hasMultiplePlans ? (
                <div className="flex items-center gap-2 text-xs text-gray-600 dark:text-gray-400">
                  <span className="font-medium">
                    {t("usage.multiplePlans", {
                      count: usage?.data?.length || 0,
                      defaultValue: "{{count}} plans",
                    })}
                  </span>
                </div>
              ) : (
                <UsageFooter
                  provider={provider}
                  usageEnabled={usageEnabled}
                  usageQuery={usageQuery}
                  inline={true}
                />
              )}
              {hasMultiplePlans && (
                <button
                  type="button"
                  aria-expanded={isExpanded}
                  aria-label={
                    isExpanded
                      ? t("usage.collapse", { defaultValue: "Collapse" })
                      : t("usage.expand", { defaultValue: "Expand" })
                  }
                  onClick={(e) => {
                    e.stopPropagation();
                    setIsExpanded(!isExpanded);
                  }}
                  className="p-1 rounded hover:bg-gray-100 dark:hover:bg-gray-800 transition-colors text-gray-500 dark:text-gray-400 flex-shrink-0"
                  title={
                    isExpanded
                      ? t("usage.collapse", { defaultValue: "Collapse" })
                      : t("usage.expand", { defaultValue: "Expand" })
                  }
                >
                  {isExpanded ? (
                    <ChevronUp size={14} />
                  ) : (
                    <ChevronDown size={14} />
                  )}
                </button>
              )}
            </div>
          </div>

          <div className="flex items-center gap-1.5 flex-shrink-0">
            <ProviderActions
              appId={appId}
              providerId={provider.id}
              isCurrent={isCurrent}
              isInConfig={isInConfig}
              isConfigStatusLoading={isConfigStatusLoading}
              isTesting={isTesting}
              isActionPending={isActionPending}
              isProxyTakeover={isProxyTakeover}
              isOfficialBlockedByProxy={isOfficialBlockedByProxy}
              isReadOnly={isHermesReadOnly}
              isOmo={isAnyOmo}
              onSwitch={() => onSwitch(provider)}
              onEdit={() => onEdit(provider)}
              onDuplicate={() => onDuplicate(provider)}
              onTest={
                // 连通检测对第三方/自定义/Copilot/Codex-OAuth 供应商开放（这些正是旧的
                // 真实请求探测会误报、而可达性探测能正确处理的对象）。官方供应商
                // (category === "official") 一律隐藏：它们 base_url 故意留空、走客户端
                // 默认/OAuth 端点，cc-switch 没有可靠的探测目标（尤其 Claude Desktop
                // 官方是原生 1P 模式，根本不在请求路径上）。
                onTest && provider.category !== "official"
                  ? () => onTest(provider)
                  : undefined
              }
              onConfigureUsage={
                (isOfficial && !supportsOfficialSubscription) ||
                isCopilot ||
                (isCodexOauth && !isBoundCodexOfficial) ||
                isXaiOauth
                  ? undefined
                  : () => onConfigureUsage(provider)
              }
              onDelete={() => onDelete(provider)}
              onRemoveFromConfig={
                onRemoveFromConfig
                  ? () => onRemoveFromConfig(provider)
                  : undefined
              }
              onDisableOmo={handleDisableAnyOmo}
              onOpenTerminal={
                onOpenTerminal ? () => onOpenTerminal(provider) : undefined
              }
              onShare={canShare ? handleShare : undefined}
              onPreview={canPreview ? () => setPreviewOpen(true) : undefined}
              isAutoFailoverEnabled={isAutoFailoverEnabled}
              isInFailoverQueue={isInFailoverQueue}
              onToggleFailover={
                supportsOfficialRouting ? undefined : onToggleFailover
              }
              // OpenClaw: default model
              isDefaultModel={isDefaultModel}
              isRemovalProtected={isRemovalProtected}
              isStateChangeProtected={isStateChangeProtected}
              defaultModelOptions={openclawDefaultModelOptions}
              onSetAsDefault={onSetAsDefault}
            />
          </div>
        </div>
      </div>

      {canPreview && previewOpen && (
        <LiveWritePreviewDialog
          open={previewOpen}
          appId={appId}
          providerId={provider.id}
          providerName={provider.name}
          onOpenChange={setPreviewOpen}
          onConfirm={() => onSwitch(provider)}
          confirmLabel={t("provider.enable")}
        />
      )}

      {isExpanded && hasMultiplePlans && (
        <div className="mt-4 pt-4 border-t border-border-default">
          <UsageFooter
            provider={provider}
            usageEnabled={usageEnabled}
            usageQuery={usageQuery}
            inline={false}
          />
        </div>
      )}
    </div>
  );
}

/** Memoised: re-renders only when its own props change (PERF-20). */
export const ProviderCard = memo(ProviderCardImpl);
