/**
 * Deep link import confirmation (body). A lazy chunk rendered by
 * DeepLinkImportHost, which listens for the events (CCS-1104).
 */
import { lazy, Suspense, useState, useEffect } from "react";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { useTranslation } from "react-i18next";
import { PromptConfirmation } from "./deeplink/PromptConfirmation";
import { McpConfirmation } from "./deeplink/McpConfirmation";
import { SkillConfirmation } from "./deeplink/SkillConfirmation";
import { UnusualEnvConsent } from "./deeplink/UnusualEnvConsent";
import { ProviderConfirmation } from "./deeplink/ProviderConfirmation";
import { useDeeplinkImport } from "./deeplink/useDeeplinkImport";
import { DeeplinkField } from "./deeplink/ProviderConfigDetails";
import { maskApiKey } from "./deeplink/deeplinkConfig";

// Signed pack review (CCS-735), loaded only for `resource=pack` links.
const PackImportPanel = lazy(() => import("./packs/PackImportPanel"));

export interface DeepLinkImportDialogProps {
  request: DeepLinkImportRequest | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/** Title and description keys per link resource. */
const HEADINGS: Record<string, [string, string]> = {
  prompt: ["deeplink.importPrompt", "deeplink.importPromptDescription"],
  mcp: ["deeplink.importMcp", "deeplink.importMcpDescription"],
  skill: ["deeplink.importSkill", "deeplink.importSkillDescription"],
  pack: ["packs.importTitle", "packs.importDescription"],
};
const DEFAULT_HEADING: [string, string] = [
  "deeplink.confirmImport",
  "deeplink.confirmImportDescription",
];

/** The usage-query script settings carried by the link. */
function DeeplinkUsageScriptDetails({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();
  const enabled = request.usageEnabled !== false;
  return (
    <div className="space-y-3 pt-2 border-t border-border-default">
      <DeeplinkField label={t("deeplink.usageScript")}>
        <span
          className={`inline-flex items-center px-2 py-0.5 rounded-md text-xs font-medium ${
            enabled
              ? "bg-green-100 dark:bg-green-900/30 text-green-700 dark:text-green-300"
              : "bg-gray-100 dark:bg-gray-800 text-gray-600 dark:text-gray-400"
          }`}
        >
          {enabled
            ? t("deeplink.usageScriptEnabled")
            : t("deeplink.usageScriptDisabled")}
        </span>
      </DeeplinkField>

      {request.usageApiKey && request.usageApiKey !== request.apiKey && (
        <DeeplinkField
          label={t("deeplink.usageApiKey")}
          valueClassName="font-mono text-muted-foreground"
        >
          {maskApiKey(request.usageApiKey, 12)}
        </DeeplinkField>
      )}

      {request.usageBaseUrl && request.usageBaseUrl !== request.endpoint && (
        <DeeplinkField
          label={t("deeplink.usageBaseUrl")}
          valueClassName="break-all"
        >
          {request.usageBaseUrl}
        </DeeplinkField>
      )}

      {request.usageAutoInterval && request.usageAutoInterval > 0 && (
        <DeeplinkField label={t("deeplink.usageAutoInterval")}>
          {t("deeplink.usageAutoIntervalValue", {
            minutes: request.usageAutoInterval,
          })}
        </DeeplinkField>
      )}
    </div>
  );
}

export function DeepLinkImportDialog({
  request,
  open: isOpen,
  onOpenChange: setIsOpen,
}: DeepLinkImportDialogProps) {
  const { t } = useTranslation();
  // CCS-407: consent for env variables outside the allowlist, per request.
  const [envConsent, setEnvConsent] = useState(false);
  useEffect(() => {
    setEnvConsent(false);
  }, [request]);
  const unusualEnvKeys = request?.unusualEnvKeys ?? [];
  const needsEnvConsent = unusualEnvKeys.length > 0 && !envConsent;

  const { isImporting, handleImport } = useDeeplinkImport({
    request,
    allowUnusualEnv: unusualEnvKeys.length > 0 && envConsent,
    onDone: () => setIsOpen(false),
  });

  const handleCancel = () => {
    setIsOpen(false);
  };

  const [titleKey, descriptionKey] =
    (request && HEADINGS[request.resource]) || DEFAULT_HEADING;

  return (
    <Dialog open={isOpen && !!request} onOpenChange={setIsOpen}>
      <DialogContent className="sm:max-w-[500px]" zIndex="top">
        {request && (
          <>
            {/* Left-aligned header, overriding the centred default. */}
            <DialogHeader className="text-left sm:text-left">
              <DialogTitle>{t(titleKey)}</DialogTitle>
              <DialogDescription>{t(descriptionKey)}</DialogDescription>
            </DialogHeader>

            {request.resource === "pack" && (
              <Suspense fallback={null}>
                <PackImportPanel
                  url={request.packUrl ?? ""}
                  onClose={handleCancel}
                />
              </Suspense>
            )}

            {request.resource !== "pack" && (
              <>
                <div className="space-y-4 px-8 py-4 max-h-[60vh] overflow-y-auto [scrollbar-width:thin] [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar]:block [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-gray-200 dark:[&::-webkit-scrollbar-thumb]:bg-gray-700">
                  {request.resource === "prompt" && (
                    <PromptConfirmation request={request} />
                  )}
                  {request.resource === "mcp" && (
                    <McpConfirmation request={request} />
                  )}
                  {request.resource === "skill" && (
                    <SkillConfirmation request={request} />
                  )}

                  <UnusualEnvConsent
                    keys={unusualEnvKeys}
                    checked={envConsent}
                    onCheckedChange={setEnvConsent}
                  />

                  {(request.resource === "provider" || !request.resource) && (
                    <ProviderConfirmation
                      request={request}
                      unusualEnvKeys={unusualEnvKeys}
                      usageDetails={
                        request.usageScript && (
                          <DeeplinkUsageScriptDetails request={request} />
                        )
                      }
                    />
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
                    disabled={isImporting || needsEnvConsent}
                  >
                    {isImporting
                      ? t("deeplink.importing")
                      : t("deeplink.import")}
                  </Button>
                </DialogFooter>
              </>
            )}
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
