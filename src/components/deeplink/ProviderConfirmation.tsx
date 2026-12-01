/**
 * Review of a provider deep link (CCS-1211): app, name, endpoints, masked
 * key, models, notes, config file and usage script.
 */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { ProviderIcon } from "../ProviderIcon";
import { maskApiKey } from "./deeplinkConfig";
import {
  DeeplinkConfigFileDetails,
  DeeplinkField,
} from "./ProviderConfigDetails";

function ModelFields({ request }: { request: DeepLinkImportRequest }) {
  const { t } = useTranslation();
  // Claude links carry per-role models; other apps a single model.
  const rows: Array<[string, string | undefined]> =
    request.app === "claude"
      ? [
          ["deeplink.haikuModel", request.haikuModel],
          ["deeplink.sonnetModel", request.sonnetModel],
          ["deeplink.opusModel", request.opusModel],
          ["deeplink.multiModel", request.model],
        ]
      : [["deeplink.model", request.model]];
  return (
    <>
      {rows.map(([labelKey, value]) =>
        value ? (
          <DeeplinkField
            key={labelKey}
            label={t(labelKey)}
            valueClassName="font-mono"
          >
            {value}
          </DeeplinkField>
        ) : null,
      )}
    </>
  );
}

export function ProviderConfirmation({
  request,
  unusualEnvKeys,
  usageDetails,
}: {
  request: DeepLinkImportRequest;
  unusualEnvKeys: string[];
  /** The usage-script settings, rendered by the dialog. */
  usageDetails?: ReactNode;
}) {
  const { t } = useTranslation();
  const hasConfigFile = !!(request.config || request.configUrl);

  return (
    <>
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

      <DeeplinkField
        label={t("deeplink.app")}
        valueClassName="font-medium capitalize"
      >
        {request.app}
      </DeeplinkField>

      <DeeplinkField
        label={t("deeplink.providerName")}
        valueClassName="font-medium"
      >
        {request.name}
      </DeeplinkField>

      <DeeplinkField
        label={t("deeplink.homepage")}
        valueClassName="break-all text-blue-600 dark:text-blue-400"
      >
        {request.homepage}
      </DeeplinkField>

      <DeeplinkField
        label={t("deeplink.endpoint")}
        alignStart
        labelClassName="pt-0.5"
        valueClassName="break-all space-y-1"
      >
        {request.endpoint?.split(",").map((ep, idx) => (
          <div
            key={idx}
            className={idx === 0 ? "font-medium" : "text-muted-foreground"}
          >
            {idx === 0 ? "🔹 " : "└ "}
            {ep.trim()}
            {idx === 0 && request.endpoint?.includes(",") && (
              <span className="text-xs text-muted-foreground ml-2">
                ({t("deeplink.primaryEndpoint")})
              </span>
            )}
          </div>
        ))}
      </DeeplinkField>

      <DeeplinkField
        label={t("deeplink.apiKey")}
        valueClassName="font-mono text-muted-foreground"
      >
        {maskApiKey(request.apiKey, 20)}
      </DeeplinkField>

      <ModelFields request={request} />

      {request.notes && (
        <DeeplinkField
          label={t("deeplink.notes")}
          alignStart
          valueClassName="text-muted-foreground"
        >
          {request.notes}
        </DeeplinkField>
      )}

      {hasConfigFile && (
        <DeeplinkConfigFileDetails
          request={request}
          unusualEnvKeys={unusualEnvKeys}
        />
      )}

      {usageDetails}

      <div className="rounded-lg bg-yellow-50 dark:bg-yellow-900/20 p-3 text-sm text-yellow-800 dark:text-yellow-200">
        {t("deeplink.warning")}
      </div>
    </>
  );
}
