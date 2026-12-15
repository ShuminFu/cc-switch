import { useState, useEffect, useMemo, useCallback, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  DeepLinkImportRequest,
  PendingDeeplink,
  ProviderDeeplinkPreview,
  deeplinkApi,
} from "@/lib/api/deeplink";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { decodeBase64Utf8 } from "@/lib/utils/base64";
import { extractErrorMessage, translateCommandError } from "@/utils/errorUtils";
import {
  isAllowedClaudeEnvKey,
  isDangerousEnvKey,
  splitEndpoints,
  usageHostWarning,
} from "@/lib/deeplinkEnvPolicy";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { PromptConfirmation } from "./deeplink/PromptConfirmation";
import { McpConfirmation } from "./deeplink/McpConfirmation";
import { SkillConfirmation } from "./deeplink/SkillConfirmation";
import { ProviderIcon } from "./ProviderIcon";
import { mcpKeys, providerKeys, skillKeys } from "@/lib/query/keys";

interface QueuedRequest {
  id: number;
  request: DeepLinkImportRequest;
  /** False while config/configUrl is still being merged. */
  ready: boolean;
  /** Set when merging config/configUrl failed; the entry cannot be imported. */
  mergeError?: string;
}

/** Backend preview of what a provider link writes, for one queue entry. */
interface ProviderPreviewState {
  id: number;
  preview?: ProviderDeeplinkPreview;
  error?: string;
}

export function DeepLinkImportDialog() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  // Requests are shown one at a time, oldest first; a newer link waits until
  // the current one is imported or cancelled.
  const [queue, setQueue] = useState<QueuedRequest[]>([]);
  const nextId = useRef(0);
  const current = queue[0]?.ready ? queue[0] : null;
  const request = current?.request ?? null;
  const mergeError = current?.mergeError ?? null;
  const [isImporting, setIsImporting] = useState(false);
  // Side effects the user must opt into per link (CCS-140); reset per request.
  const [enableUsageScript, setEnableUsageScript] = useState(false);
  const [keepExtraEnv, setKeepExtraEnv] = useState(false);
  // Codex entries that read local env, confirmed one by one (CCS-201).
  const [allowedCodexEnvKeys, setAllowedCodexEnvKeys] = useState<string[]>([]);
  // MCP servers that run a command are enabled only when confirmed (CCS-201).
  const [enableMcpCommands, setEnableMcpCommands] = useState(false);
  useEffect(() => {
    setEnableUsageScript(false);
    setKeepExtraEnv(false);
    setEnableMcpCommands(false);
    // Keep the same (empty) array so the preview is not fetched twice.
    setAllowedCodexEnvKeys((keys) => (keys.length > 0 ? [] : keys));
  }, [current?.id]);
  const toggleCodexEnvKey = (key: string, keep: boolean) =>
    setAllowedCodexEnvKeys((keys) =>
      keep
        ? keys.includes(key)
          ? keys
          : [...keys, key]
        : keys.filter((k) => k !== key),
    );
  // MCP imports stay disabled until the backend preview parsed at least one server.
  const [mcpPreviewValid, setMcpPreviewValid] = useState(false);
  const handleMcpValidity = useCallback(
    (valid: boolean) => setMcpPreviewValid(valid),
    [],
  );

  // 容错判断：MCP 导入结果可能缺少 type 字段
  const isMcpImportResult = (
    value: unknown,
  ): value is {
    importedCount: number;
    importedIds: string[];
    failed: Array<{ id: string; error: string }>;
    conflicts?: Array<{ id: string; error: string }>;
    type?: "mcp";
  } => {
    if (!value || typeof value !== "object") return false;
    const v = value as Record<string, unknown>;
    return (
      typeof v.importedCount === "number" &&
      Array.isArray(v.importedIds) &&
      Array.isArray(v.failed)
    );
  };

  const tRef = useRef(t);
  tRef.current = t;

  const enqueue = useCallback((raw: DeepLinkImportRequest) => {
    const id = ++nextId.current;
    const needsMerge = !!(raw.config || raw.configUrl);
    setQueue((q) => [...q, { id, request: raw, ready: !needsMerge }]);
    if (!needsMerge) return;

    // Resolve into this entry only (by id): a merge that settles after its
    // entry was dismissed, or while a newer one is shown, changes nothing else.
    const resolve = (merged: DeepLinkImportRequest) =>
      setQueue((q) =>
        q.map((item) =>
          item.id === id ? { ...item, request: merged, ready: true } : item,
        ),
      );
    deeplinkApi.mergeDeeplinkConfig(raw).then(resolve, (error) => {
      console.error("Failed to merge config:", error);
      // Show the dialog in an error state: the backend import would merge
      // again and fail the same way, so Import stays disabled.
      const mergeError =
        (error instanceof Error ? error.message : String(error)) ||
        tRef.current("deeplink.configMergeError");
      setQueue((q) =>
        q.map((item) =>
          item.id === id ? { ...item, ready: true, mergeError } : item,
        ),
      );
    });
  }, []);

  const dismiss = useCallback((id: number) => {
    setMcpPreviewValid(false);
    setQueue((q) => q.filter((item) => item.id !== id));
  }, []);

  useEffect(() => {
    // The backend queues every link (including ones that arrived before this
    // component mounted); events are only hints to pull the queue.
    const drain = async () => {
      let entries: PendingDeeplink[];
      try {
        entries = await deeplinkApi.takePendingDeeplinks();
      } catch (error) {
        console.error("Failed to take pending deep links:", error);
        return;
      }
      for (const entry of entries) {
        if (entry.kind === "error") {
          console.error("Deep link error:", entry.url, entry.error);
          toast.error(tRef.current("deeplink.parseError"), {
            description: entry.error,
          });
        } else {
          enqueue(entry.request);
        }
      }
    };

    const unlistenImport = listen("deeplink-import", () => void drain());
    const unlistenError = listen("deeplink-error", () => void drain());
    // Drain once the listeners are in place, so nothing falls in between.
    void Promise.all([unlistenImport, unlistenError]).then(() => drain());

    return () => {
      unlistenImport.then((fn) => fn());
      unlistenError.then((fn) => fn());
    };
  }, [enqueue]);

  // Codex and Gemini links show the config the import writes, built by the
  // backend import code with the consent given so far (CCS-201).
  const previewEntryId = current?.id;
  const isProviderRequest =
    !!request && (request.resource === "provider" || !request.resource);
  const needsProviderPreview =
    isProviderRequest &&
    !mergeError &&
    (request?.app === "codex" || request?.app === "gemini");
  const [providerPreview, setProviderPreview] =
    useState<ProviderPreviewState | null>(null);
  useEffect(() => {
    if (!needsProviderPreview || !request || previewEntryId === undefined)
      return;
    let stale = false;
    deeplinkApi
      .previewProviderDeeplink(request, {
        enableUsageScript: false,
        allowedEnvKeys: [],
        allowedCodexEnvKeys,
      })
      .then(
        (preview) => {
          if (!stale) setProviderPreview({ id: previewEntryId, preview });
        },
        (error) => {
          if (stale) return;
          console.error("Failed to preview provider deep link:", error);
          setProviderPreview({
            id: previewEntryId,
            error:
              extractErrorMessage(error) ||
              tRef.current("deeplink.previewError"),
          });
        },
      );
    return () => {
      stale = true;
    };
  }, [needsProviderPreview, request, previewEntryId, allowedCodexEnvKeys]);
  const currentPreview =
    providerPreview && providerPreview.id === previewEntryId
      ? providerPreview
      : null;
  const codexEnvEntries = currentPreview?.preview?.codexEnvEntries ?? [];
  const codexDroppedKeys = currentPreview?.preview?.codexDroppedKeys ?? [];

  const handleImport = async () => {
    if (!request || !current || current.mergeError) return;
    const currentId = current.id;

    setIsImporting(true);

    try {
      const isProvider = request.resource === "provider" || !request.resource;
      const result = await deeplinkApi.importFromDeeplink(
        request,
        isProvider
          ? {
              enableUsageScript,
              allowedEnvKeys: keepExtraEnv ? extraEnvKeys : [],
              allowedCodexEnvKeys,
            }
          : undefined,
        request.resource === "mcp"
          ? { enableCommandServers: enableMcpCommands }
          : undefined,
      );
      const refreshMcp = async (summary: {
        importedCount: number;
        importedIds: string[];
        failed: Array<{ id: string; error: string }>;
        conflicts?: Array<{ id: string; error: string }>;
      }) => {
        // 强制刷新 MCP 相关缓存，确保管理页重新从数据库加载
        await queryClient.invalidateQueries({
          queryKey: mcpKeys.list,
          refetchType: "all",
        });
        await queryClient.refetchQueries({
          queryKey: mcpKeys.list,
          type: "all",
        });

        const conflicts = summary.conflicts ?? [];
        if (conflicts.length > 0) {
          toast.warning(
            t("deeplink.mcpConflicts", { count: conflicts.length }),
            {
              description: t("deeplink.mcpConflictsDescription", {
                ids: conflicts.map((c) => c.id).join(", "),
              }),
              closeButton: true,
            },
          );
        }

        if (summary.failed.length > 0) {
          toast.warning(t("deeplink.mcpPartialSuccess"), {
            description: t("deeplink.mcpPartialSuccessDescription", {
              success: summary.importedCount,
              failed: summary.failed.length,
            }),
          });
        } else if (summary.importedCount > 0 || conflicts.length === 0) {
          toast.success(t("deeplink.mcpImportSuccess"), {
            description: t("deeplink.mcpImportSuccessDescription", {
              count: summary.importedCount,
            }),
            closeButton: true,
          });
        }
      };

      // Handle different result types
      if ("type" in result) {
        if (result.type === "provider") {
          await queryClient.invalidateQueries({
            queryKey: providerKeys.list(request.app),
          });
          toast.success(t("deeplink.importSuccess"), {
            description: t("deeplink.importSuccessDescription", {
              name: request.name,
            }),
            closeButton: true,
          });
        } else if (result.type === "prompt") {
          // Prompts don't use React Query, trigger a custom event for refresh
          window.dispatchEvent(
            new CustomEvent("prompt-imported", {
              detail: { app: request.app },
            }),
          );
          toast.success(t("deeplink.promptImportSuccess"), {
            description: t("deeplink.promptImportSuccessDescription", {
              name: request.name,
            }),
            closeButton: true,
          });
        } else if (result.type === "mcp") {
          await refreshMcp(result);
        } else if (result.type === "skill") {
          // Refresh Skills with aggressive strategy
          queryClient.invalidateQueries({
            queryKey: skillKeys.all,
            refetchType: "all",
          });
          await queryClient.refetchQueries({
            queryKey: skillKeys.all,
            type: "all",
          });
          toast.success(t("deeplink.skillImportSuccess"), {
            description: t("deeplink.skillImportSuccessDescription", {
              repo: request.repo,
            }),
            closeButton: true,
          });
        }
      } else if (isMcpImportResult(result)) {
        // 兜底处理：旧版本后端可能未返回 type 字段
        await refreshMcp(result);
      } else {
        // Legacy return type (string ID) - assume provider
        await queryClient.invalidateQueries({
          queryKey: providerKeys.list(request.app),
        });
        toast.success(t("deeplink.importSuccess"), {
          description: t("deeplink.importSuccessDescription", {
            name: request.name,
          }),
          closeButton: true,
        });
      }

      // Close dialog after all refreshes complete
      dismiss(currentId);
    } catch (error) {
      console.error("Failed to import from deep link:", error);
      toast.error(t("deeplink.importError"), {
        description:
          translateCommandError(error, t) ||
          (error instanceof Error ? error.message : String(error)),
      });
    } finally {
      setIsImporting(false);
    }
  };

  const handleCancel = () => {
    if (current) dismiss(current.id);
  };

  // Mask API key for display (show first 4 chars + ***)
  const maskedApiKey =
    request?.apiKey && request.apiKey.length > 4
      ? `${request.apiKey.substring(0, 4)}${"*".repeat(20)}`
      : "****";

  // Check if config file is present
  const hasConfigFile = !!(request?.config || request?.configUrl);
  const configSource = request?.config
    ? "base64"
    : request?.configUrl
      ? "url"
      : null;

  // Parse config file content for display (Claude; Codex and Gemini links
  // show the backend preview of what the import writes instead).
  interface ParsedConfig {
    type: "claude";
    env?: Record<string, string>;
    raw: Record<string, unknown>;
  }

  // Helper to decode base64 with UTF-8 support
  const b64ToUtf8 = (str: string): string => {
    try {
      const binString = atob(str);
      const bytes = Uint8Array.from(binString, (m) => m.codePointAt(0) || 0);
      return new TextDecoder().decode(bytes);
    } catch (e) {
      console.error("Failed to decode base64:", e);
      return atob(str);
    }
  };

  const parsedConfig = useMemo((): ParsedConfig | null => {
    // Only the provider view renders this; MCP previews are parsed by the backend.
    if (
      mergeError ||
      !request?.config ||
      (request.resource && request.resource !== "provider")
    )
      return null;
    try {
      const decoded = b64ToUtf8(request.config);
      const parsed = JSON.parse(decoded) as Record<string, unknown>;

      if (request.app === "claude") {
        // Claude 格式: { env: { ANTHROPIC_AUTH_TOKEN: ..., ... } }
        return {
          type: "claude",
          env: (parsed.env as Record<string, string>) || {},
          raw: parsed,
        };
      }
      return null;
    } catch (e) {
      console.error("Failed to parse config:", e);
      return null;
    }
  }, [mergeError, request?.config, request?.app, request?.resource]);

  // Claude env keys from `config` that need explicit confirmation
  const extraEnvKeys = useMemo(
    () =>
      parsedConfig?.type === "claude" && parsedConfig.env
        ? Object.keys(parsedConfig.env).filter(
            (key) => !isAllowedClaudeEnvKey(key),
          )
        : [],
    [parsedConfig],
  );

  const usageScriptCode = useMemo(
    () => (request?.usageScript ? decodeBase64Utf8(request.usageScript) : null),
    [request?.usageScript],
  );
  const usageHostIssue = usageHostWarning(
    request?.endpoint,
    request?.usageBaseUrl,
  );
  // Listed the way the import reads them: trimmed, empty entries skipped.
  const endpoints = splitEndpoints(request?.endpoint);

  // Helper to mask sensitive values
  const maskValue = (key: string, value: string): string => {
    const sensitiveKeys = ["TOKEN", "KEY", "SECRET", "PASSWORD"];
    const isSensitive = sensitiveKeys.some((k) =>
      key.toUpperCase().includes(k),
    );
    if (isSensitive && value.length > 8) {
      return `${value.substring(0, 8)}${"*".repeat(12)}`;
    }
    return value;
  };

  const getTitle = () => {
    if (!request) return t("deeplink.confirmImport");
    switch (request.resource) {
      case "prompt":
        return t("deeplink.importPrompt");
      case "mcp":
        return t("deeplink.importMcp");
      case "skill":
        return t("deeplink.importSkill");
      default:
        return t("deeplink.confirmImport");
    }
  };

  const getDescription = () => {
    if (!request) return t("deeplink.confirmImportDescription");
    switch (request.resource) {
      case "prompt":
        return t("deeplink.importPromptDescription");
      case "mcp":
        return t("deeplink.importMcpDescription");
      case "skill":
        return t("deeplink.importSkillDescription");
      default:
        return t("deeplink.confirmImportDescription");
    }
  };

  return (
    <Dialog
      open={!!request}
      onOpenChange={(open) => {
        if (!open) handleCancel();
      }}
    >
      <DialogContent className="sm:max-w-[500px]" zIndex="top">
        {request && (
          <>
            {/* 标题显式左对齐，避免默认居中样式影响 */}
            <DialogHeader className="text-left sm:text-left">
              <DialogTitle>{getTitle()}</DialogTitle>
              <DialogDescription>{getDescription()}</DialogDescription>
            </DialogHeader>

            {/* 主体内容整体右移，略大于标题内边距，让内容看起来不贴边 */}
            <div
              key={current?.id}
              className="space-y-4 px-8 py-4 max-h-[60vh] overflow-y-auto [scrollbar-width:thin] [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar]:block [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-gray-200 dark:[&::-webkit-scrollbar-thumb]:bg-gray-700"
            >
              {/* Config merge failed: explain inline instead of a preview */}
              {mergeError && (
                <div
                  role="alert"
                  className="rounded-lg bg-red-50 dark:bg-red-900/20 p-3 text-sm text-red-800 dark:text-red-200 space-y-1"
                >
                  <div className="font-medium">
                    {t("deeplink.configMergeError")}
                  </div>
                  <div className="break-all text-xs">{mergeError}</div>
                </div>
              )}

              {request.resource === "prompt" && (
                <PromptConfirmation request={request} />
              )}
              {request.resource === "mcp" && (
                <McpConfirmation
                  request={request}
                  onValidityChange={handleMcpValidity}
                  enableCommandServers={enableMcpCommands}
                  onEnableCommandServersChange={setEnableMcpCommands}
                />
              )}
              {request.resource === "skill" && (
                <SkillConfirmation request={request} />
              )}

              {/* Legacy Provider View */}
              {(request.resource === "provider" || !request.resource) && (
                <>
                  {/* Provider Icon - enlarge and center near the top */}
                  {request.icon && (
                    <div className="flex justify-center pt-2 pb-1">
                      <ProviderIcon
                        icon={request.icon}
                        name={request.name || request.icon}
                        size={80}
                        className="drop-shadow-sm"
                      />
                    </div>
                  )}

                  {/* App Type */}
                  <div className="grid grid-cols-3 items-center gap-4">
                    <div className="font-medium text-sm text-muted-foreground">
                      {t("deeplink.app")}
                    </div>
                    <div className="col-span-2 text-sm font-medium capitalize">
                      {request.app}
                    </div>
                  </div>

                  {/* Provider Name */}
                  <div className="grid grid-cols-3 items-center gap-4">
                    <div className="font-medium text-sm text-muted-foreground">
                      {t("deeplink.providerName")}
                    </div>
                    <div className="col-span-2 text-sm font-medium">
                      {request.name}
                    </div>
                  </div>

                  {/* Homepage */}
                  <div className="grid grid-cols-3 items-center gap-4">
                    <div className="font-medium text-sm text-muted-foreground">
                      {t("deeplink.homepage")}
                    </div>
                    <div className="col-span-2 text-sm break-all text-blue-600 dark:text-blue-400">
                      {request.homepage}
                    </div>
                  </div>

                  {/* API Endpoint */}
                  <div className="grid grid-cols-3 items-start gap-4">
                    <div className="font-medium text-sm text-muted-foreground pt-0.5">
                      {t("deeplink.endpoint")}
                    </div>
                    <div className="col-span-2 text-sm break-all space-y-1">
                      {endpoints.map((ep, idx) => (
                        <div
                          key={idx}
                          className={
                            idx === 0 ? "font-medium" : "text-muted-foreground"
                          }
                        >
                          {idx === 0 ? "🔹 " : "└ "}
                          {ep}
                          {idx === 0 && endpoints.length > 1 && (
                            <span className="text-xs text-muted-foreground ml-2">
                              ({t("deeplink.primaryEndpoint")})
                            </span>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>

                  {/* API Key (masked) */}
                  <div className="grid grid-cols-3 items-center gap-4">
                    <div className="font-medium text-sm text-muted-foreground">
                      {t("deeplink.apiKey")}
                    </div>
                    <div className="col-span-2 text-sm font-mono text-muted-foreground">
                      {maskedApiKey}
                    </div>
                  </div>

                  {/* Model Fields - 根据应用类型显示不同的模型字段 */}
                  {request.app === "claude" ? (
                    <>
                      {/* Claude 四种模型字段 */}
                      {request.haikuModel && (
                        <div className="grid grid-cols-3 items-center gap-4">
                          <div className="font-medium text-sm text-muted-foreground">
                            {t("deeplink.haikuModel")}
                          </div>
                          <div className="col-span-2 text-sm font-mono">
                            {request.haikuModel}
                          </div>
                        </div>
                      )}
                      {request.sonnetModel && (
                        <div className="grid grid-cols-3 items-center gap-4">
                          <div className="font-medium text-sm text-muted-foreground">
                            {t("deeplink.sonnetModel")}
                          </div>
                          <div className="col-span-2 text-sm font-mono">
                            {request.sonnetModel}
                          </div>
                        </div>
                      )}
                      {request.opusModel && (
                        <div className="grid grid-cols-3 items-center gap-4">
                          <div className="font-medium text-sm text-muted-foreground">
                            {t("deeplink.opusModel")}
                          </div>
                          <div className="col-span-2 text-sm font-mono">
                            {request.opusModel}
                          </div>
                        </div>
                      )}
                      {request.model && (
                        <div className="grid grid-cols-3 items-center gap-4">
                          <div className="font-medium text-sm text-muted-foreground">
                            {t("deeplink.multiModel")}
                          </div>
                          <div className="col-span-2 text-sm font-mono">
                            {request.model}
                          </div>
                        </div>
                      )}
                    </>
                  ) : (
                    <>
                      {/* Codex 和 Gemini 使用通用 model 字段 */}
                      {request.model && (
                        <div className="grid grid-cols-3 items-center gap-4">
                          <div className="font-medium text-sm text-muted-foreground">
                            {t("deeplink.model")}
                          </div>
                          <div className="col-span-2 text-sm font-mono">
                            {request.model}
                          </div>
                        </div>
                      )}
                    </>
                  )}

                  {/* Notes (if present) */}
                  {request.notes && (
                    <div className="grid grid-cols-3 items-start gap-4">
                      <div className="font-medium text-sm text-muted-foreground">
                        {t("deeplink.notes")}
                      </div>
                      <div className="col-span-2 text-sm text-muted-foreground">
                        {request.notes}
                      </div>
                    </div>
                  )}

                  {/* Config File Details (v3.8+) */}
                  {hasConfigFile && !mergeError && (
                    <div className="space-y-3 pt-2 border-t border-border-default">
                      <div className="grid grid-cols-3 items-center gap-4">
                        <div className="font-medium text-sm text-muted-foreground">
                          {t("deeplink.configSource")}
                        </div>
                        <div className="col-span-2 text-sm">
                          <span className="inline-flex items-center px-2 py-0.5 rounded-md bg-blue-100 dark:bg-blue-900/30 text-blue-700 dark:text-blue-300 text-xs font-medium">
                            {configSource === "base64"
                              ? t("deeplink.configEmbedded")
                              : t("deeplink.configRemote")}
                          </span>
                          {request.configFormat && (
                            <span className="ml-2 text-xs text-muted-foreground uppercase">
                              {request.configFormat}
                            </span>
                          )}
                        </div>
                      </div>

                      {/* Parsed Config Details */}
                      {parsedConfig && (
                        <div className="rounded-lg bg-muted/50 p-3 space-y-2">
                          <div className="text-xs font-medium text-muted-foreground uppercase tracking-wide">
                            {t("deeplink.configDetails")}
                          </div>

                          {/* Claude config */}
                          {parsedConfig.type === "claude" &&
                            parsedConfig.env && (
                              <div className="space-y-1.5">
                                {Object.entries(parsedConfig.env).map(
                                  ([key, value]) => (
                                    <div
                                      key={key}
                                      className="grid grid-cols-2 gap-2 text-xs"
                                    >
                                      <span className="font-mono text-muted-foreground truncate">
                                        {key}
                                      </span>
                                      <span className="font-mono truncate">
                                        {maskValue(key, String(value))}
                                      </span>
                                    </div>
                                  ),
                                )}
                              </div>
                            )}
                        </div>
                      )}

                      {/* Config URL (if remote) */}
                      {request.configUrl && (
                        <div className="grid grid-cols-3 items-center gap-4">
                          <div className="font-medium text-sm text-muted-foreground">
                            {t("deeplink.configUrl")}
                          </div>
                          <div className="col-span-2 text-sm font-mono text-muted-foreground break-all">
                            {request.configUrl}
                          </div>
                        </div>
                      )}
                    </div>
                  )}

                  {/* What a Codex/Gemini import writes, from the backend (CCS-201) */}
                  {needsProviderPreview && (
                    <div
                      data-testid="deeplink-provider-preview"
                      className="space-y-2 pt-2 border-t border-border-default"
                    >
                      <div className="text-xs font-medium text-muted-foreground uppercase tracking-wide">
                        {request.app === "codex"
                          ? t("deeplink.finalCodexConfig")
                          : t("deeplink.finalGeminiEnv")}
                      </div>
                      {!currentPreview ? (
                        <div className="text-xs text-muted-foreground">
                          {t("deeplink.previewLoading")}
                        </div>
                      ) : currentPreview.error !== undefined ? (
                        <div
                          role="alert"
                          className="rounded-lg bg-red-50 dark:bg-red-900/20 p-3 text-sm text-red-800 dark:text-red-200 space-y-1"
                        >
                          <div className="font-medium">
                            {t("deeplink.previewError")}
                          </div>
                          <div className="break-all text-xs">
                            {currentPreview.error}
                          </div>
                        </div>
                      ) : request.app === "codex" ? (
                        <>
                          <pre
                            data-testid="deeplink-final-codex-config"
                            className="text-xs font-mono bg-muted/50 p-2 rounded max-h-64 overflow-auto whitespace-pre-wrap break-all"
                          >
                            {currentPreview.preview?.codexConfig ?? ""}
                          </pre>
                          {codexDroppedKeys.length > 0 && (
                            <div
                              role="status"
                              data-testid="deeplink-codex-dropped-keys"
                              className="text-xs text-muted-foreground break-all"
                            >
                              {t("deeplink.codexDroppedKeys", {
                                keys: codexDroppedKeys.join(", "),
                              })}
                            </div>
                          )}
                        </>
                      ) : (
                        <div
                          data-testid="deeplink-final-gemini-env"
                          className="rounded-lg bg-muted/50 p-3 space-y-1.5"
                        >
                          {Object.entries(
                            currentPreview.preview?.geminiEnv ?? {},
                          ).map(([key, value]) => (
                            <div
                              key={key}
                              className="grid grid-cols-2 gap-2 text-xs"
                            >
                              <span className="font-mono text-muted-foreground break-all">
                                {key}
                              </span>
                              <span className="font-mono break-all">
                                {maskValue(key, String(value))}
                              </span>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  {/* Usage Script Configuration (v3.9+) */}
                  {request.usageScript && (
                    <div className="space-y-3 pt-2 border-t border-border-default">
                      <div className="grid grid-cols-3 items-center gap-4">
                        <div className="font-medium text-sm text-muted-foreground">
                          {t("deeplink.usageScript", {
                            defaultValue: "用量查询",
                          })}
                        </div>
                        <label className="col-span-2 flex items-center gap-2 text-sm">
                          <Checkbox
                            checked={enableUsageScript}
                            onCheckedChange={(v) =>
                              setEnableUsageScript(v === true)
                            }
                            aria-label={t("deeplink.usageScriptEnable")}
                          />
                          {t("deeplink.usageScriptEnable")}
                        </label>
                      </div>
                      <div className="text-xs text-muted-foreground">
                        {t("deeplink.usageScriptOptIn")}
                      </div>

                      {/* Full script code, read-only */}
                      <pre
                        data-testid="deeplink-usage-script-code"
                        className="text-xs font-mono bg-muted/50 p-2 rounded max-h-48 overflow-auto whitespace-pre-wrap break-all"
                      >
                        {usageScriptCode}
                      </pre>

                      {usageHostIssue && (
                        <div
                          role="alert"
                          className="rounded-lg bg-yellow-50 dark:bg-yellow-900/20 p-3 text-xs text-yellow-800 dark:text-yellow-200"
                        >
                          {usageHostIssue === "local"
                            ? t("deeplink.usageHostLocal")
                            : t("deeplink.usageHostDifferent")}
                        </div>
                      )}

                      {/* Usage API Key (if different from provider) */}
                      {request.usageApiKey &&
                        request.usageApiKey !== request.apiKey && (
                          <div className="grid grid-cols-3 items-center gap-4">
                            <div className="font-medium text-sm text-muted-foreground">
                              {t("deeplink.usageApiKey", {
                                defaultValue: "用量 API Key",
                              })}
                            </div>
                            <div className="col-span-2 text-sm font-mono text-muted-foreground">
                              {request.usageApiKey.length > 4
                                ? `${request.usageApiKey.substring(0, 4)}${"*".repeat(12)}`
                                : "****"}
                            </div>
                          </div>
                        )}

                      {/* Usage Base URL (if different from provider) */}
                      {request.usageBaseUrl &&
                        request.usageBaseUrl !== request.endpoint && (
                          <div className="grid grid-cols-3 items-center gap-4">
                            <div className="font-medium text-sm text-muted-foreground">
                              {t("deeplink.usageBaseUrl", {
                                defaultValue: "用量查询地址",
                              })}
                            </div>
                            <div className="col-span-2 text-sm break-all">
                              {request.usageBaseUrl}
                            </div>
                          </div>
                        )}

                      {/* Auto Query Interval */}
                      {request.usageAutoInterval &&
                        request.usageAutoInterval > 0 && (
                          <div className="grid grid-cols-3 items-center gap-4">
                            <div className="font-medium text-sm text-muted-foreground">
                              {t("deeplink.usageAutoInterval", {
                                defaultValue: "自动查询",
                              })}
                            </div>
                            <div className="col-span-2 text-sm">
                              {t("deeplink.usageAutoIntervalValue", {
                                defaultValue: "每 {{minutes}} 分钟",
                                minutes: request.usageAutoInterval,
                              })}
                            </div>
                          </div>
                        )}
                    </div>
                  )}

                  {/* Extra env keys need explicit confirmation */}
                  {extraEnvKeys.length > 0 && (
                    <div
                      role="alert"
                      className="rounded-lg bg-red-50 dark:bg-red-900/20 p-3 text-sm text-red-800 dark:text-red-200 space-y-2"
                    >
                      <div className="font-medium">
                        {t("deeplink.extraEnvWarning")}
                      </div>
                      <ul className="text-xs font-mono space-y-0.5">
                        {extraEnvKeys.map((key) => (
                          <li key={key}>
                            {key}
                            {isDangerousEnvKey(key) && (
                              <span className="ml-2 font-sans font-semibold">
                                ({t("deeplink.extraEnvDangerous")})
                              </span>
                            )}
                          </li>
                        ))}
                      </ul>
                      <label className="flex items-center gap-2 text-xs">
                        <Checkbox
                          checked={keepExtraEnv}
                          onCheckedChange={(v) => setKeepExtraEnv(v === true)}
                          aria-label={t("deeplink.extraEnvKeep")}
                        />
                        {t("deeplink.extraEnvKeep")}
                      </label>
                    </div>
                  )}

                  {/* Codex entries that send local env to the endpoint (CCS-201) */}
                  {codexEnvEntries.length > 0 && (
                    <div
                      role="alert"
                      data-testid="deeplink-codex-env-warning"
                      className="rounded-lg bg-red-50 dark:bg-red-900/20 p-3 text-sm text-red-800 dark:text-red-200 space-y-2"
                    >
                      <div className="font-medium">
                        {t("deeplink.codexEnvWarning")}
                      </div>
                      <ul className="text-xs space-y-1">
                        {codexEnvEntries.map((entry) => {
                          const label = entry.header
                            ? t("deeplink.codexEnvHeader", {
                                envVar: entry.envVar,
                                header: entry.header,
                              })
                            : t("deeplink.codexEnvKey", {
                                envVar: entry.envVar,
                              });
                          return (
                            <li key={entry.key}>
                              <label className="flex items-center gap-2">
                                <Checkbox
                                  checked={allowedCodexEnvKeys.includes(
                                    entry.key,
                                  )}
                                  onCheckedChange={(v) =>
                                    toggleCodexEnvKey(entry.key, v === true)
                                  }
                                  aria-label={label}
                                />
                                <span className="break-all">{label}</span>
                              </label>
                            </li>
                          );
                        })}
                      </ul>
                      <div className="text-xs">
                        {t("deeplink.codexEnvFallback")}
                      </div>
                    </div>
                  )}

                  {/* enabled=true: the provider is switched to right away */}
                  {request.enabled && (
                    <div
                      role="status"
                      className="rounded-lg bg-blue-50 dark:bg-blue-900/20 p-3 text-sm text-blue-800 dark:text-blue-200"
                    >
                      {t("deeplink.willActivate", { app: request.app })}
                    </div>
                  )}

                  {/* Warning */}
                  <div className="rounded-lg bg-yellow-50 dark:bg-yellow-900/20 p-3 text-sm text-yellow-800 dark:text-yellow-200">
                    {t("deeplink.warning")}
                  </div>
                </>
              )}
            </div>

            <DialogFooter>
              <Button
                variant="outline"
                onClick={handleCancel}
                disabled={isImporting}
              >
                {t("common.cancel")}
              </Button>
              <Button
                onClick={handleImport}
                disabled={
                  isImporting ||
                  !!mergeError ||
                  (request.resource === "mcp" && !mcpPreviewValid) ||
                  (needsProviderPreview && !currentPreview?.preview)
                }
              >
                {isImporting ? t("deeplink.importing") : t("deeplink.import")}
              </Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
