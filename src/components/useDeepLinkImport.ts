import { useState, useEffect, useMemo, useRef, useCallback } from "react";
import { listen } from "@tauri-apps/api/event";
import { DeepLinkImportRequest, deeplinkApi } from "@/lib/api/deeplink";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";
import { logger } from "@/lib/log";

interface DeeplinkError {
  url: string;
  error: string;
}

/** UX-09: one incoming link, waiting in the queue. */
interface QueuedLink {
  id: number;
  raw: DeepLinkImportRequest;
}

/**
 * UX-09: state of the link's config file.
 * - none: no config (or it was dropped by "import without remote config")
 * - needsConsent: a remote `configUrl` the user has not agreed to fetch yet
 * - merging: fetching / merging the config
 * - merged: merged into the request (shown for review)
 * - failed: merging failed; import is blocked unless the user chooses to
 *   import without the config
 */
type ConfigState = "none" | "needsConsent" | "merging" | "merged" | "failed";

/** REF-26: state and handlers of `DeepLinkImportDialog`. */
export function useDeepLinkImport() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  // UX-09: links arriving while one is open are queued, never overwrite it
  const [queue, setQueue] = useState<QueuedLink[]>([]);
  const current = queue[0] ?? null;
  const currentIdRef = useRef<number | null>(null);
  currentIdRef.current = current?.id ?? null;
  const nextIdRef = useRef(1);
  const [request, setRequest] = useState<DeepLinkImportRequest | null>(null);
  const [configState, setConfigState] = useState<ConfigState>("none");
  const [mergeError, setMergeError] = useState<string | null>(null);
  const [isImporting, setIsImporting] = useState(false);

  const mergeConfig = useCallback(
    async (entry: QueuedLink) => {
      setConfigState("merging");
      setMergeError(null);
      try {
        const merged = await deeplinkApi.mergeDeeplinkConfig(entry.raw);
        if (currentIdRef.current !== entry.id) return;
        setRequest(merged);
        setConfigState("merged");
      } catch (error) {
        if (currentIdRef.current !== entry.id) return;
        logger.error("Failed to merge config:", error);
        const message = error instanceof Error ? error.message : String(error);
        setMergeError(message);
        setConfigState("failed");
        toast.error(t("deeplink.configMergeError"), { description: message });
      }
    },
    [t],
  );

  // A new head of the queue: show it; inline (base64) configs are merged
  // right away (no network), remote ones wait for the user's consent.
  useEffect(() => {
    if (!current) {
      setRequest(null);
      setConfigState("none");
      setMergeError(null);
      return;
    }
    setRequest(current.raw);
    setMergeError(null);
    if (current.raw.config) {
      void mergeConfig(current);
    } else if (current.raw.configUrl) {
      setConfigState("needsConsent");
    } else {
      setConfigState("none");
    }
  }, [current, mergeConfig]);

  const advanceQueue = () => setQueue((q) => q.slice(1));

  // 容错判断：MCP 导入结果可能缺少 type 字段
  const isMcpImportResult = (
    value: unknown,
  ): value is {
    importedCount: number;
    importedIds: string[];
    failed: Array<{ id: string; error: string }>;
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

  useEffect(() => {
    // Listen for deep link import events (UX-09: queued, de-duplicated)
    const showRequest = (payload: DeepLinkImportRequest) => {
      const key = JSON.stringify(payload);
      setQueue((q) =>
        q.some((entry) => JSON.stringify(entry.raw) === key)
          ? q
          : [...q, { id: nextIdRef.current++, raw: payload }],
      );
    };

    const unlistenImport = listen<DeepLinkImportRequest>(
      "deeplink-import",
      (event) => showRequest(event.payload),
    );

    // Cold start: the link the app was launched with was parsed before this
    // dialog could listen, so the backend keeps it for us.
    deeplinkApi
      .takePendingDeeplink()
      .then((pending) => {
        if (!pending) return;
        if (pending.kind === "import") return showRequest(pending.request);
        logger.error("Deep link error:", pending);
        toast.error(t("deeplink.parseError"), { description: pending.error });
      })
      .catch((error: unknown) => {
        logger.error("Failed to read the launch deep link:", error);
      });

    // Listen for deep link error events
    const unlistenError = listen<DeeplinkError>("deeplink-error", (event) => {
      logger.error("Deep link error:", event.payload);
      toast.error(t("deeplink.parseError"), {
        description: event.payload.error,
      });
    });

    return () => {
      void unlistenImport.then((fn) => fn());
      void unlistenError.then((fn) => fn());
    };
  }, [t]);

  const handleImport = async (withoutConfig = false) => {
    if (!request) return;
    // UX-09: never import a payload whose config could not be merged, unless
    // the user explicitly chose to import it without the config.
    if (!withoutConfig && configState !== "none" && configState !== "merged") {
      return;
    }
    const payload: DeepLinkImportRequest = withoutConfig
      ? {
          ...request,
          config: undefined,
          configUrl: undefined,
          configFormat: undefined,
        }
      : request;

    setIsImporting(true);

    try {
      const result = await deeplinkApi.importFromDeeplink(payload);
      const refreshMcp = async (summary: {
        importedCount: number;
        importedIds: string[];
        failed: Array<{ id: string; error: string }>;
        skippedExisting?: string[];
      }) => {
        // 强制刷新 MCP 相关缓存，确保管理页重新从数据库加载
        await queryClient.invalidateQueries({
          queryKey: queryKeys.mcp.all,
          refetchType: "all",
        });
        await queryClient.refetchQueries({
          queryKey: queryKeys.mcp.all,
          type: "all",
        });

        if ((summary.skippedExisting?.length ?? 0) > 0) {
          toast.info(
            t("deeplink.mcp.skippedExisting", {
              count: summary.skippedExisting?.length ?? 0,
            }),
          );
        }
        if (summary.failed.length > 0) {
          toast.warning(t("deeplink.mcpPartialSuccess"), {
            description: t("deeplink.mcpPartialSuccessDescription", {
              success: summary.importedCount,
              failed: summary.failed.length,
            }),
          });
        } else {
          toast.success(t("deeplink.mcpImportSuccess"), {
            description: t("deeplink.mcpImportSuccessDescription", {
              count: summary.importedCount,
            }),
            closeButton: true,
          });
        }
      };

      // Handle different result types
      // `in` throws on a primitive; the legacy string-id branch below must
      // stay reachable.
      if (typeof result === "object" && result !== null && "type" in result) {
        if (result.type === "provider") {
          await queryClient.invalidateQueries({
            queryKey: queryKeys.providers.byApp(request.app),
          });
          toast.success(t("deeplink.importSuccess"), {
            description: t("deeplink.importSuccessDescription", {
              name: request.name,
            }),
            closeButton: true,
          });
        } else if (result.type === "prompt") {
          // REF-27: prompts are react-query data; refresh the imported app's list
          await queryClient.invalidateQueries({
            queryKey: request.app
              ? queryKeys.prompts.byApp(request.app)
              : queryKeys.prompts.all,
          });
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
          void queryClient.invalidateQueries({
            queryKey: queryKeys.skills.all,
            refetchType: "all",
          });
          await queryClient.refetchQueries({
            queryKey: queryKeys.skills.all,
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
          queryKey: queryKeys.providers.byApp(request.app),
        });
        toast.success(t("deeplink.importSuccess"), {
          description: t("deeplink.importSuccessDescription", {
            name: request.name,
          }),
          closeButton: true,
        });
      }

      // Close (or show the next queued link) after all refreshes complete
      advanceQueue();
    } catch (error) {
      logger.error("Failed to import from deep link:", error);
      toast.error(t("deeplink.importError"), {
        description: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setIsImporting(false);
    }
  };

  const handleCancel = () => {
    if (isImporting) return;
    advanceQueue();
  };

  // Mask API key for display (show first 4 chars + ***)
  const maskedApiKey =
    request?.apiKey && request.apiKey.length > 4
      ? `${request.apiKey.substring(0, 4)}${"*".repeat(20)}`
      : "****";

  // Check if config file is present
  const hasConfigFile = !!(request?.config || request?.configUrl);
  const configBlocksImport =
    configState === "needsConsent" ||
    configState === "merging" ||
    configState === "failed";
  const configSource = request?.config
    ? "base64"
    : request?.configUrl
      ? "url"
      : null;

  // Parse config file content for display
  interface ParsedConfig {
    type: "claude" | "codex" | "gemini";
    env?: Record<string, string>;
    auth?: Record<string, string>;
    tomlConfig?: string;
    raw: Record<string, unknown>;
  }

  // Helper to decode base64 with UTF-8 support
  const b64ToUtf8 = (str: string): string => {
    try {
      const binString = atob(str);
      const bytes = Uint8Array.from(binString, (m) => m.codePointAt(0) || 0);
      return new TextDecoder().decode(bytes);
    } catch (e) {
      logger.error("Failed to decode base64:", e);
      return atob(str);
    }
  };

  const parsedConfig = useMemo((): ParsedConfig | null => {
    if (!request?.config) return null;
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
      } else if (request.app === "codex") {
        // Codex 格式: { auth: { OPENAI_API_KEY: ... }, config: "TOML string" }
        return {
          type: "codex",
          auth: (parsed.auth as Record<string, string>) || {},
          tomlConfig: (parsed.config as string) || "",
          raw: parsed,
        };
      } else if (request.app === "gemini") {
        // Gemini 格式: 扁平结构 { GEMINI_API_KEY: ..., GEMINI_BASE_URL: ... }
        return {
          type: "gemini",
          env: parsed as Record<string, string>,
          raw: parsed,
        };
      }
      return null;
    } catch (e) {
      logger.error("Failed to parse config:", e);
      return null;
    }
  }, [request?.config, request?.app]);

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

  return {
    queue,
    current,
    request,
    setRequest,
    configState,
    mergeError,
    isImporting,
    mergeConfig,
    handleImport,
    handleCancel,
    maskedApiKey,
    hasConfigFile,
    configBlocksImport,
    configSource,
    parsedConfig,
    maskValue,
    getTitle,
    getDescription,
  };
}
