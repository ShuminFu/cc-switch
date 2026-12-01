/**
 * Review of a signed team bundle before import (CCS-723): signer trust,
 * per-entry selection, MCP and unusual-env consent.
 */
import { useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AlertTriangle, ShieldCheck } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { McpConfirmation } from "@/components/deeplink/McpConfirmation";
import { LazyOperationPreview } from "@/components/preview/LazyOperationPreview";
import { UnusualEnvConsent } from "@/components/deeplink/UnusualEnvConsent";
import {
  teamBundlesApi,
  type BundleSelection,
  type TeamBundlePreview,
} from "@/lib/api/teamBundles";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  encodeBase64Utf8,
  hasRef,
  refKey,
  toggleId,
  toggleRef,
} from "./bundleSelection";

type RoutingEntry = NonNullable<TeamBundlePreview["bundle"]["routing"]>[number];

function RoutingDetails({ entry }: { entry: RoutingEntry }) {
  const { t } = useTranslation();
  return (
    <>
      <span className="text-xs text-muted-foreground">
        {t("teamBundles.routingSummary", {
          rules: entry.rules.length,
          aliases: entry.aliases.length,
        })}
      </span>
      <ul className="mt-1 space-y-0.5 font-mono text-xs">
        {entry.rules.map((rule, i) => (
          <li key={`r${i}`}>
            {i + 1}. {rule.name || rule.when.model || "*"} →{" "}
            {rule.providers.length > 0
              ? rule.providers.join(", ")
              : t("teamBundles.routingAnyProvider")}
            {rule.model ? ` (${rule.model})` : ""}
          </li>
        ))}
        {entry.aliases.map((alias) => (
          <li key={`a${alias.alias}`}>
            {alias.alias} = {alias.model}
          </li>
        ))}
      </ul>
    </>
  );
}

function SignerNotice({
  preview,
  trustSigner,
  onTrustSigner,
}: {
  preview: TeamBundlePreview;
  trustSigner: boolean;
  onTrustSigner: (on: boolean) => void;
}) {
  const { t } = useTranslation();
  return (
    <div
      className={
        preview.trusted
          ? "flex items-start gap-2 rounded-md border border-emerald-500/40 bg-emerald-500/10 p-2"
          : "flex items-start gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-2"
      }
    >
      {preview.trusted ? (
        <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-600" />
      ) : (
        <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-600" />
      )}
      <div className="space-y-1">
        <p>
          {t(
            preview.ownKey
              ? "teamBundles.signedByYou"
              : preview.trusted
                ? "teamBundles.signedByTrusted"
                : "teamBundles.signedByUnknown",
            { keyId: preview.keyId },
          )}
        </p>
        {!preview.trusted && (
          <label className="flex items-center gap-2 text-xs">
            <Checkbox
              checked={trustSigner}
              onCheckedChange={(v) => onTrustSigner(v === true)}
            />
            {t("teamBundles.trustSigner")}
          </label>
        )}
      </div>
    </div>
  );
}

export function BundleImportReview({
  path,
  preview,
  passphrase,
  onClose,
}: {
  path: string;
  preview: TeamBundlePreview;
  /** Passphrase of an encrypted bundle (CCS-1317). */
  passphrase?: string;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { bundle } = preview;
  const [selection, setSelection] = useState<BundleSelection>({
    providers: bundle.providers.map((p) => ({
      app: p.app,
      id: p.provider.id,
    })),
    mcpServers: bundle.mcpServers.map((s) => s.id),
    prompts: bundle.prompts.map((p) => ({ app: p.app, id: p.prompt.id })),
    // Replacing routing rules is opt-in.
    routing: [],
  });
  const routing = bundle.routing ?? [];
  const [trustSigner, setTrustSigner] = useState(false);
  const [allowUnusual, setAllowUnusual] = useState(false);

  const mcpRequest = useMemo((): DeepLinkImportRequest | null => {
    const chosen = bundle.mcpServers.filter((s) =>
      selection.mcpServers.includes(s.id),
    );
    if (chosen.length === 0) return null;
    const mcpServers = Object.fromEntries(chosen.map((s) => [s.id, s.server]));
    const apps = new Set<string>();
    for (const server of chosen) {
      for (const [app, on] of Object.entries(server.apps ?? {})) {
        if (on) apps.add(app);
      }
    }
    return {
      version: "v1",
      resource: "mcp",
      apps: [...apps].join(","),
      config: encodeBase64Utf8(JSON.stringify({ mcpServers })),
    };
  }, [bundle.mcpServers, selection.mcpServers]);

  const importBundle = useAppMutation({
    mutationFn: () =>
      teamBundlesApi.import(
        path,
        selection,
        trustSigner,
        allowUnusual,
        passphrase,
      ),
    onSuccess: async (result) => {
      toast.success(
        t("teamBundles.imported", {
          providers: result.providers,
          mcp: result.mcpServers,
          prompts: result.prompts,
          routing: result.routing,
        }),
      );
      await queryClient.invalidateQueries({ queryKey: queryKeys.routing.all });
      await queryClient.invalidateQueries({
        queryKey: queryKeys.providers.all,
      });
      await queryClient.invalidateQueries({ queryKey: queryKeys.mcp.all });
      await queryClient.invalidateQueries({
        queryKey: queryKeys.trustedKeys,
      });
      onClose();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const blocked =
    (!preview.trusted && !trustSigner) ||
    (preview.unusualEnvKeys.length > 0 && !allowUnusual);

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-2xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>
            {t("teamBundles.reviewTitle", { name: bundle.name })}
          </DialogTitle>
          <DialogDescription>
            {t("teamBundles.reviewDescription")}
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-[60vh] space-y-4 overflow-y-auto pr-1 text-sm">
          <SignerNotice
            preview={preview}
            trustSigner={trustSigner}
            onTrustSigner={setTrustSigner}
          />
          {bundle.secretsIncluded && (
            <p className="text-xs text-amber-600">
              {t("teamBundles.containsSecrets")}
            </p>
          )}

          {bundle.providers.length > 0 && (
            <section className="space-y-1">
              <h4 className="font-medium">{t("teamBundles.providers")}</h4>
              {bundle.providers.map(({ app, provider }) => {
                const ref = { app, id: provider.id };
                return (
                  <label key={refKey(ref)} className="flex items-start gap-2">
                    <Checkbox
                      checked={hasRef(selection.providers, ref)}
                      onCheckedChange={(v) =>
                        setSelection((s) => ({
                          ...s,
                          providers: toggleRef(s.providers, ref, v === true),
                        }))
                      }
                    />
                    <span className="min-w-0">
                      <span className="font-medium">{provider.name}</span>{" "}
                      <span className="text-xs text-muted-foreground">
                        {t(`apps.${app}`)}
                      </span>
                      <pre className="mt-1 max-h-32 overflow-auto rounded bg-muted/40 p-1 font-mono text-xs">
                        {JSON.stringify(provider.settingsConfig, null, 2)}
                      </pre>
                    </span>
                  </label>
                );
              })}
            </section>
          )}

          {bundle.mcpServers.length > 0 && (
            <section className="space-y-2">
              <h4 className="font-medium">{t("teamBundles.mcpServers")}</h4>
              <div className="flex flex-wrap gap-3">
                {bundle.mcpServers.map((server) => (
                  <label key={server.id} className="flex items-center gap-1">
                    <Checkbox
                      checked={selection.mcpServers.includes(server.id)}
                      onCheckedChange={(v) =>
                        setSelection((s) => ({
                          ...s,
                          mcpServers: toggleId(
                            s.mcpServers,
                            server.id,
                            v === true,
                          ),
                        }))
                      }
                    />
                    {server.name || server.id}
                  </label>
                ))}
              </div>
              {mcpRequest && <McpConfirmation request={mcpRequest} />}
            </section>
          )}

          {bundle.prompts.length > 0 && (
            <section className="space-y-1">
              <h4 className="font-medium">{t("teamBundles.prompts")}</h4>
              {bundle.prompts.map(({ app, prompt }) => {
                const ref = { app, id: prompt.id };
                return (
                  <label key={refKey(ref)} className="flex items-center gap-2">
                    <Checkbox
                      checked={hasRef(selection.prompts, ref)}
                      onCheckedChange={(v) =>
                        setSelection((s) => ({
                          ...s,
                          prompts: toggleRef(s.prompts, ref, v === true),
                        }))
                      }
                    />
                    {prompt.name}
                    <span className="text-xs text-muted-foreground">
                      {t(`apps.${app}`)}
                    </span>
                  </label>
                );
              })}
            </section>
          )}

          {routing.length > 0 && (
            <section className="space-y-1">
              <h4 className="font-medium">{t("teamBundles.routing")}</h4>
              <p className="text-xs text-muted-foreground">
                {t("teamBundles.routingReplaces")}
              </p>
              {routing.map((entry) => (
                <label key={entry.app} className="flex items-start gap-2">
                  <Checkbox
                    checked={selection.routing.includes(entry.app)}
                    onCheckedChange={(v) =>
                      setSelection((s) => ({
                        ...s,
                        routing: toggleId(s.routing, entry.app, v === true),
                      }))
                    }
                  />
                  <span className="min-w-0">
                    <span className="font-medium">
                      {t(`apps.${entry.app}`)}
                    </span>{" "}
                    <RoutingDetails entry={entry} />
                  </span>
                </label>
              ))}
            </section>
          )}

          <UnusualEnvConsent
            keys={preview.unusualEnvKeys}
            checked={allowUnusual}
            onCheckedChange={setAllowUnusual}
          />

          {/* CCS-1303: the exact files and rows the import writes. */}
          <LazyOperationPreview
            op={{
              kind: "teamBundleImport",
              path,
              selection,
              trustSigner,
              allowUnusualEnv: allowUnusual,
              ...(passphrase ? { passphrase } : {}),
            }}
            enabled={!blocked}
          />
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button
            disabled={blocked || importBundle.isPending}
            onClick={() => importBundle.mutate()}
          >
            {t("teamBundles.import")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
