import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { deeplinkApi, type DeepLinkImportRequest } from "@/lib/api/deeplink";
import { queryKeys } from "@/lib/query/keys";
import { logError } from "@/lib/log";
import { isMcpImportResult, type McpImportSummary } from "./deeplinkConfig";

/**
 * Runs a confirmed deep link import and refreshes what it changed
 * (CCS-1211): providers, prompts, MCP servers or skills.
 */
export function useDeeplinkImport({
  request,
  allowUnusualEnv,
  onDone,
}: {
  request: DeepLinkImportRequest | null;
  allowUnusualEnv: boolean;
  onDone: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [isImporting, setIsImporting] = useState(false);

  const refreshMcp = async (summary: McpImportSummary) => {
    // Force a reload so the MCP page reads the database again.
    await queryClient.invalidateQueries({
      queryKey: queryKeys.mcp.all,
      refetchType: "all",
    });
    await queryClient.refetchQueries({
      queryKey: queryKeys.mcp.all,
      type: "all",
    });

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

  const refreshProviders = async (req: DeepLinkImportRequest) => {
    await queryClient.invalidateQueries({
      queryKey: req.app
        ? queryKeys.providers.list(req.app)
        : queryKeys.providers.all,
    });
    toast.success(t("deeplink.importSuccess"), {
      description: t("deeplink.importSuccessDescription", { name: req.name }),
      closeButton: true,
    });
  };

  const handleImport = async () => {
    if (!request) return;
    setIsImporting(true);
    try {
      const result = await deeplinkApi.importFromDeeplink({
        ...request,
        allowUnusualEnv,
      });

      if ("type" in result) {
        if (result.type === "provider") {
          await refreshProviders(request);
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
          queryClient.invalidateQueries({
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
        // Older backends return an MCP summary without `type`.
        await refreshMcp(result);
      } else {
        // Legacy return type (string ID) - assume provider
        await refreshProviders(request);
      }

      // Close dialog after all refreshes complete
      onDone();
    } catch (error) {
      logError("Failed to import from deep link:", error);
      toast.error(t("deeplink.importError"), {
        description: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setIsImporting(false);
    }
  };

  return { isImporting, handleImport };
}
