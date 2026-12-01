/**
 * Team-bundle export (CCS-723): this device's signing key and the
 * selection of providers, prompts, MCP servers and routing rules to sign.
 */
import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Download, KeyRound } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { settingsApi, type AppId } from "@/lib/api";
import { teamBundlesApi, type BundleSelection } from "@/lib/api/teamBundles";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { queryKeys } from "@/lib/query/keys";
import { providersListOptions } from "@/lib/query/queries";
import {
  allMcpServersOptions,
  bundlePromptsOptions,
  signingKeyOptions,
} from "@/lib/query/teamBundles";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  EMPTY_BUNDLE_SELECTION,
  hasRef,
  selectionCount,
  toggleId,
  toggleRef,
} from "./bundleSelection";

export const BUNDLE_APPS: AppId[] = ["claude", "codex", "gemini", "opencode"];

/** Shortest passphrase the backend accepts for an encrypted bundle. */
const MIN_PASSPHRASE = 8;

function CheckItem({
  checked,
  onChange,
  children,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  children: ReactNode;
}) {
  return (
    <label className="flex items-center gap-2 text-xs">
      <Checkbox
        checked={checked}
        onCheckedChange={(v) => onChange(v === true)}
      />
      {children}
    </label>
  );
}

function SigningKeyRow() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const key = useQuery(signingKeyOptions());
  const generate = useAppMutation({
    mutationFn: () => teamBundlesApi.generateSigningKey(),
    onSuccess: () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.teamBundles.signingKey,
      }),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      <KeyRound className="h-4 w-4 text-muted-foreground" />
      {key.data ? (
        <span className="font-mono">
          {t("teamBundles.keyId", { keyId: key.data.keyId })}
        </span>
      ) : (
        <span className="text-muted-foreground">{t("teamBundles.noKey")}</span>
      )}
      <Button
        size="sm"
        variant="ghost"
        disabled={generate.isPending}
        onClick={() => generate.mutate()}
      >
        {t(key.data ? "teamBundles.regenerateKey" : "teamBundles.generateKey")}
      </Button>
    </div>
  );
}

export interface BundleExportPanelProps {
  /** Pre-selected entries, e.g. providers picked in the provider list. */
  initialSelection?: BundleSelection;
  initialApp?: AppId;
}

export function BundleExportPanel({
  initialSelection,
  initialApp,
}: BundleExportPanelProps) {
  const { t } = useTranslation();
  const [app, setApp] = useState<AppId>(initialApp ?? "claude");
  const [name, setName] = useState("");
  const [includeSecrets, setIncludeSecrets] = useState(false);
  // CCS-1317: a bundle with secrets is encrypted with this passphrase.
  const [exportPassphrase, setExportPassphrase] = useState("");
  const [selection, setSelection] = useState<BundleSelection>(
    initialSelection ?? EMPTY_BUNDLE_SELECTION,
  );

  const key = useQuery(signingKeyOptions());
  const providers = useQuery(providersListOptions(app));
  const prompts = useQuery(bundlePromptsOptions(app));
  const mcp = useQuery(allMcpServersOptions());

  const exportBundle = useAppMutation({
    mutationFn: async () => {
      const path = await settingsApi.saveFileDialog(
        `${name.trim() || "team"}.ccswitch-bundle.json`,
      );
      if (!path) return null;
      return teamBundlesApi.export(
        path,
        name.trim() || "team",
        selection,
        includeSecrets,
        includeSecrets ? exportPassphrase : undefined,
      );
    },
    onSuccess: (result) => {
      if (result) {
        toast.success(
          includeSecrets
            ? t("teamBundles.exportedEncrypted")
            : t("teamBundles.exported"),
        );
        setExportPassphrase("");
      }
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const count = selectionCount(selection);

  return (
    <>
      <SigningKeyRow />
      {key.data && (
        <div className="space-y-2 rounded-md border border-border p-3">
          <div className="flex flex-wrap gap-2">
            <Input
              className="h-8 w-48"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t("teamBundles.name")}
              aria-label={t("teamBundles.name")}
            />
            <div className="flex flex-wrap gap-1">
              {BUNDLE_APPS.map((id) => (
                <Button
                  key={id}
                  size="sm"
                  variant={id === app ? "secondary" : "ghost"}
                  onClick={() => setApp(id)}
                >
                  {t(`apps.${id}`)}
                </Button>
              ))}
            </div>
          </div>
          <div className="grid gap-2 sm:grid-cols-3">
            <div className="space-y-1">
              <p className="text-xs font-medium">
                {t("teamBundles.providers")}
              </p>
              {Object.values(providers.data?.providers ?? {}).map(
                (provider) => {
                  const ref = { app, id: provider.id };
                  return (
                    <CheckItem
                      key={provider.id}
                      checked={hasRef(selection.providers, ref)}
                      onChange={(on) =>
                        setSelection((s) => ({
                          ...s,
                          providers: toggleRef(s.providers, ref, on),
                        }))
                      }
                    >
                      {provider.name}
                    </CheckItem>
                  );
                },
              )}
            </div>
            <div className="space-y-1">
              <p className="text-xs font-medium">{t("teamBundles.prompts")}</p>
              {Object.values(prompts.data ?? {}).map((prompt) => {
                const ref = { app, id: prompt.id };
                return (
                  <CheckItem
                    key={prompt.id}
                    checked={hasRef(selection.prompts, ref)}
                    onChange={(on) =>
                      setSelection((s) => ({
                        ...s,
                        prompts: toggleRef(s.prompts, ref, on),
                      }))
                    }
                  >
                    {prompt.name}
                  </CheckItem>
                );
              })}
            </div>
            <div className="space-y-1">
              <p className="text-xs font-medium">
                {t("teamBundles.mcpServers")}
              </p>
              {Object.values(mcp.data ?? {}).map((server) => (
                <CheckItem
                  key={server.id}
                  checked={selection.mcpServers.includes(server.id)}
                  onChange={(on) =>
                    setSelection((s) => ({
                      ...s,
                      mcpServers: toggleId(s.mcpServers, server.id, on),
                    }))
                  }
                >
                  {server.name || server.id}
                </CheckItem>
              ))}
            </div>
          </div>
          <CheckItem
            checked={selection.routing.includes(app)}
            onChange={(on) =>
              setSelection((s) => ({
                ...s,
                routing: toggleId(s.routing, app, on),
              }))
            }
          >
            {t("teamBundles.routingExport")}
          </CheckItem>
          <CheckItem checked={includeSecrets} onChange={setIncludeSecrets}>
            {t("teamBundles.includeSecrets")}
          </CheckItem>
          {includeSecrets && (
            <div className="space-y-1">
              <Input
                type="password"
                className="h-8 w-64"
                value={exportPassphrase}
                onChange={(e) => setExportPassphrase(e.target.value)}
                placeholder={t("teamBundles.passphrase")}
                aria-label={t("teamBundles.passphrase")}
                autoComplete="new-password"
              />
              <p className="text-xs text-muted-foreground">
                {t("teamBundles.passphraseHint", { min: MIN_PASSPHRASE })}
              </p>
            </div>
          )}
          <Button
            size="sm"
            disabled={
              count === 0 ||
              exportBundle.isPending ||
              (includeSecrets && exportPassphrase.length < MIN_PASSPHRASE)
            }
            onClick={() => exportBundle.mutate()}
          >
            <Download className="mr-1 h-3.5 w-3.5" />
            {t("teamBundles.export", { count })}
          </Button>
        </div>
      )}
    </>
  );
}
