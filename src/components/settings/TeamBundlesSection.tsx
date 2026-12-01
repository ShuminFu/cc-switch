/**
 * Signed team bundles (CCS-723): export a selection of providers, MCP
 * servers, prompts and routing rules (CCS-702) signed with this device's minisign key; import with
 * signature verification and the deep-link review (CCS-407).
 */
import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  AlertTriangle,
  Download,
  KeyRound,
  ShieldCheck,
  Upload,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { McpConfirmation } from "@/components/deeplink/McpConfirmation";
import { UnusualEnvConsent } from "@/components/deeplink/UnusualEnvConsent";
import { settingsApi, type AppId } from "@/lib/api";
import { mcpApi } from "@/lib/api/mcp";
import { promptsApi } from "@/lib/api/prompts";
import {
  teamBundlesApi,
  type BundleSelection,
  type EntityRef,
  type TeamBundlePreview,
} from "@/lib/api/teamBundles";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";
import { queryKeys } from "@/lib/query/keys";
import { providersListOptions } from "@/lib/query/queries";
import { extractErrorCode, extractErrorMessage } from "@/utils/errorUtils";

const APPS: AppId[] = ["claude", "codex", "gemini", "opencode"];

const refKey = (ref: EntityRef) => `${ref.app}/${ref.id}`;

function toggle<T>(list: T[], item: T, on: boolean, same: (a: T) => boolean) {
  return on
    ? [...list.filter((x) => !same(x)), item]
    : list.filter((x) => !same(x));
}

function encodeBase64Utf8(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  bytes.forEach((b) => (binary += String.fromCharCode(b)));
  return btoa(binary);
}

/** Shortest passphrase the backend accepts for an encrypted bundle. */
const MIN_PASSPHRASE = 8;

function ImportReview({
  path,
  preview,
  passphrase,
  onClose,
}: {
  path: string;
  preview: TeamBundlePreview;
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
                    onCheckedChange={(v) => setTrustSigner(v === true)}
                  />
                  {t("teamBundles.trustSigner")}
                </label>
              )}
            </div>
          </div>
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
                const checked = selection.providers.some(
                  (r) => refKey(r) === refKey(ref),
                );
                return (
                  <label key={refKey(ref)} className="flex items-start gap-2">
                    <Checkbox
                      checked={checked}
                      onCheckedChange={(v) =>
                        setSelection((s) => ({
                          ...s,
                          providers: toggle(
                            s.providers,
                            ref,
                            v === true,
                            (r) => refKey(r) === refKey(ref),
                          ),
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
                          mcpServers: toggle(
                            s.mcpServers,
                            server.id,
                            v === true,
                            (id) => id === server.id,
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
                      checked={selection.prompts.some(
                        (r) => refKey(r) === refKey(ref),
                      )}
                      onCheckedChange={(v) =>
                        setSelection((s) => ({
                          ...s,
                          prompts: toggle(
                            s.prompts,
                            ref,
                            v === true,
                            (r) => refKey(r) === refKey(ref),
                          ),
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
                        routing: toggle(
                          s.routing,
                          entry.app,
                          v === true,
                          (app) => app === entry.app,
                        ),
                      }))
                    }
                  />
                  <span className="min-w-0">
                    <span className="font-medium">
                      {t(`apps.${entry.app}`)}
                    </span>{" "}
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

export function TeamBundlesSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [app, setApp] = useState<AppId>("claude");
  const [name, setName] = useState("");
  const [includeSecrets, setIncludeSecrets] = useState(false);
  // CCS-1317: a bundle with secrets is encrypted with this passphrase.
  const [exportPassphrase, setExportPassphrase] = useState("");
  // An encrypted bundle that was opened and waits for its passphrase.
  const [locked, setLocked] = useState<string | null>(null);
  const [importPassphrase, setImportPassphrase] = useState("");
  const [selection, setSelection] = useState<BundleSelection>({
    providers: [],
    mcpServers: [],
    prompts: [],
    routing: [],
  });
  const [review, setReview] = useState<{
    path: string;
    preview: TeamBundlePreview;
    passphrase?: string;
  } | null>(null);

  const key = useQuery({
    queryKey: queryKeys.teamBundles.signingKey,
    queryFn: () => teamBundlesApi.getSigningKey(),
  });
  const providers = useQuery(providersListOptions(app));
  const prompts = useQuery({
    queryKey: queryKeys.teamBundles.prompts(app),
    queryFn: () => promptsApi.getPrompts(app),
  });
  const mcp = useQuery({
    queryKey: queryKeys.mcp.all,
    queryFn: () => mcpApi.getAllServers(),
  });

  const generate = useAppMutation({
    mutationFn: () => teamBundlesApi.generateSigningKey(),
    onSuccess: () =>
      queryClient.invalidateQueries({
        queryKey: queryKeys.teamBundles.signingKey,
      }),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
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
  const openBundle = useAppMutation({
    mutationFn: async () => {
      const path = await settingsApi.openFileDialog();
      if (!path) return null;
      try {
        return { path, preview: await teamBundlesApi.preview(path) };
      } catch (error) {
        if (extractErrorCode(error) === "team_bundle.passphrase_required") {
          setImportPassphrase("");
          setLocked(path);
          return null;
        }
        throw error;
      }
    },
    onSuccess: (result) => result && setReview(result),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const unlockBundle = useAppMutation({
    mutationFn: async (path: string) => ({
      path,
      passphrase: importPassphrase,
      preview: await teamBundlesApi.preview(path, importPassphrase),
    }),
    onSuccess: (result) => {
      setLocked(null);
      setReview(result);
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const count =
    selection.providers.length +
    selection.mcpServers.length +
    selection.prompts.length +
    selection.routing.length;

  return (
    <div className="space-y-3" data-settings-anchor="teamBundles">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="space-y-1">
          <Label>{t("settings.lifecycle.bundles")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("teamBundles.hint")}
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          disabled={openBundle.isPending}
          onClick={() => openBundle.mutate()}
        >
          <Upload className="mr-1 h-3.5 w-3.5" />
          {t("teamBundles.openBundle")}
        </Button>
      </div>

      <div className="flex flex-wrap items-center gap-2 text-xs">
        <KeyRound className="h-4 w-4 text-muted-foreground" />
        {key.data ? (
          <span className="font-mono">
            {t("teamBundles.keyId", { keyId: key.data.keyId })}
          </span>
        ) : (
          <span className="text-muted-foreground">
            {t("teamBundles.noKey")}
          </span>
        )}
        <Button
          size="sm"
          variant="ghost"
          disabled={generate.isPending}
          onClick={() => generate.mutate()}
        >
          {t(
            key.data ? "teamBundles.regenerateKey" : "teamBundles.generateKey",
          )}
        </Button>
      </div>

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
              {APPS.map((id) => (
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
                    <label
                      key={provider.id}
                      className="flex items-center gap-2 text-xs"
                    >
                      <Checkbox
                        checked={selection.providers.some(
                          (r) => refKey(r) === refKey(ref),
                        )}
                        onCheckedChange={(v) =>
                          setSelection((s) => ({
                            ...s,
                            providers: toggle(
                              s.providers,
                              ref,
                              v === true,
                              (r) => refKey(r) === refKey(ref),
                            ),
                          }))
                        }
                      />
                      {provider.name}
                    </label>
                  );
                },
              )}
            </div>
            <div className="space-y-1">
              <p className="text-xs font-medium">{t("teamBundles.prompts")}</p>
              {Object.values(prompts.data ?? {}).map((prompt) => {
                const ref = { app, id: prompt.id };
                return (
                  <label
                    key={prompt.id}
                    className="flex items-center gap-2 text-xs"
                  >
                    <Checkbox
                      checked={selection.prompts.some(
                        (r) => refKey(r) === refKey(ref),
                      )}
                      onCheckedChange={(v) =>
                        setSelection((s) => ({
                          ...s,
                          prompts: toggle(
                            s.prompts,
                            ref,
                            v === true,
                            (r) => refKey(r) === refKey(ref),
                          ),
                        }))
                      }
                    />
                    {prompt.name}
                  </label>
                );
              })}
            </div>
            <div className="space-y-1">
              <p className="text-xs font-medium">
                {t("teamBundles.mcpServers")}
              </p>
              {Object.values(mcp.data ?? {}).map((server) => (
                <label
                  key={server.id}
                  className="flex items-center gap-2 text-xs"
                >
                  <Checkbox
                    checked={selection.mcpServers.includes(server.id)}
                    onCheckedChange={(v) =>
                      setSelection((s) => ({
                        ...s,
                        mcpServers: toggle(
                          s.mcpServers,
                          server.id,
                          v === true,
                          (id) => id === server.id,
                        ),
                      }))
                    }
                  />
                  {server.name || server.id}
                </label>
              ))}
            </div>
          </div>
          <label className="flex items-center gap-2 text-xs">
            <Checkbox
              checked={selection.routing.includes(app)}
              onCheckedChange={(v) =>
                setSelection((s) => ({
                  ...s,
                  routing: toggle(s.routing, app, v === true, (a) => a === app),
                }))
              }
            />
            {t("teamBundles.routingExport")}
          </label>
          <label className="flex items-center gap-2 text-xs">
            <Checkbox
              checked={includeSecrets}
              onCheckedChange={(v) => setIncludeSecrets(v === true)}
            />
            {t("teamBundles.includeSecrets")}
          </label>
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

      {locked && (
        <form
          className="flex flex-wrap items-center gap-2 rounded-md border border-border p-3 text-xs"
          data-testid="bundle-passphrase"
          onSubmit={(e) => {
            e.preventDefault();
            unlockBundle.mutate(locked);
          }}
        >
          <span>{t("teamBundles.encryptedBundle")}</span>
          <Input
            type="password"
            className="h-8 w-56"
            value={importPassphrase}
            onChange={(e) => setImportPassphrase(e.target.value)}
            placeholder={t("teamBundles.passphrase")}
            aria-label={t("teamBundles.passphrase")}
            autoComplete="off"
          />
          <Button
            type="submit"
            size="sm"
            disabled={!importPassphrase || unlockBundle.isPending}
          >
            {t("teamBundles.unlock")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={() => setLocked(null)}
          >
            {t("common.cancel")}
          </Button>
        </form>
      )}

      {review && (
        <ImportReview
          path={review.path}
          preview={review.preview}
          passphrase={review.passphrase}
          onClose={() => setReview(null)}
        />
      )}
    </div>
  );
}
