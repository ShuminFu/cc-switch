/**
 * Settings → Preset packs (CCS-735): installed signed packs, install from
 * URL or file (with a review of the verified contents), attaching a pack's
 * usage script to a provider, and the vendor key allowlist. Lazy-loaded.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { FileUp, KeyRound, Link2, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { packsApi, type PackSummary } from "@/lib/api/packs";
import type { AppId } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { providersListOptions } from "@/lib/query/queries";
import { extractErrorMessage } from "@/utils/errorUtils";
import { PackPreviewCard } from "./PackPreviewCard";

const SCRIPT_APPS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "opencode",
  "openclaw",
  "hermes",
];

function AttachScript({ pack }: { pack: PackSummary }) {
  const { t } = useTranslation();
  const [scriptId, setScriptId] = useState(pack.usageScripts[0]?.id ?? "");
  const [app, setApp] = useState<AppId>(
    (Object.keys(pack.presets)[0] as AppId | undefined) ?? "claude",
  );
  const [providerId, setProviderId] = useState("");
  const { data: providersData } = useQuery(providersListOptions(app));
  const providers = providersData?.providers;
  const apply = useAppMutation({
    mutationFn: () =>
      packsApi.applyUsageScript({
        packId: pack.id,
        scriptId,
        app,
        providerId,
      }),
    onSuccess: () => toast.success(t("packs.scriptAttached")),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  if (pack.usageScripts.length === 0) return null;
  return (
    <div className="flex flex-wrap items-end gap-2 pt-1">
      <Select value={scriptId} onValueChange={setScriptId}>
        <SelectTrigger
          className="h-8 w-36 text-xs"
          aria-label={t("packs.script")}
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {pack.usageScripts.map((s) => (
            <SelectItem key={s.id} value={s.id}>
              {s.name}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Select
        value={app}
        onValueChange={(v) => {
          setApp(v as AppId);
          setProviderId("");
        }}
      >
        <SelectTrigger className="h-8 w-28 text-xs" aria-label={t("packs.app")}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {SCRIPT_APPS.map((a) => (
            <SelectItem key={a} value={a}>
              {a}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Select value={providerId} onValueChange={setProviderId}>
        <SelectTrigger
          className="h-8 w-44 text-xs"
          aria-label={t("packs.provider")}
        >
          <SelectValue placeholder={t("packs.provider")} />
        </SelectTrigger>
        <SelectContent>
          {Object.values(providers ?? {}).map((p) => (
            <SelectItem key={p.id} value={p.id}>
              {p.name}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Button
        size="sm"
        variant="outline"
        className="h-8 text-xs"
        disabled={!scriptId || !providerId || apply.isPending}
        onClick={() => apply.mutate()}
      >
        {t("packs.attachScript")}
      </Button>
    </div>
  );
}

function VendorKeys() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [name, setName] = useState("");
  const [publicKey, setPublicKey] = useState("");
  const { data: keys = [] } = useQuery({
    queryKey: queryKeys.packs.vendorKeys,
    queryFn: () => packsApi.vendorKeys(),
  });
  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: queryKeys.packs.all });
  const add = useAppMutation({
    mutationFn: () => packsApi.addVendorKey(name, publicKey),
    onSuccess: async () => {
      setName("");
      setPublicKey("");
      await refresh();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const remove = useAppMutation({
    mutationFn: (keyId: string) => packsApi.removeVendorKey(keyId),
    onSuccess: refresh,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  return (
    <div className="space-y-2">
      <h4 className="flex items-center gap-1.5 text-sm font-medium">
        <KeyRound className="h-3.5 w-3.5" aria-hidden="true" />
        {t("packs.vendorKeys")}
      </h4>
      <p className="text-xs text-muted-foreground">
        {t("packs.vendorKeysHint")}
      </p>
      <ul className="space-y-1">
        {keys.map((k) => (
          <li
            key={k.keyId}
            className="flex items-center gap-2 rounded-md border px-2 py-1 text-xs"
            data-testid="pack-vendor-key"
          >
            <span className="font-medium">{k.name}</span>
            <span className="font-mono text-muted-foreground">{k.keyId}</span>
            {k.builtin ? (
              <span className="ml-auto text-muted-foreground">
                {t("packs.builtinKey")}
              </span>
            ) : (
              <Button
                size="icon"
                variant="ghost"
                className="ml-auto h-6 w-6"
                aria-label={t("packs.removeKey")}
                onClick={() => remove.mutate(k.keyId)}
              >
                <Trash2 className="h-3 w-3" />
              </Button>
            )}
          </li>
        ))}
      </ul>
      <div className="grid gap-2 sm:grid-cols-[1fr_2fr_auto]">
        <Input
          className="h-8 text-xs"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t("packs.keyName")}
          aria-label={t("packs.keyName")}
        />
        <Input
          className="h-8 font-mono text-xs"
          value={publicKey}
          onChange={(e) => setPublicKey(e.target.value)}
          placeholder={t("packs.publicKey")}
          aria-label={t("packs.publicKey")}
        />
        <Button
          size="sm"
          variant="outline"
          className="h-8 text-xs"
          disabled={!name.trim() || !publicKey.trim() || add.isPending}
          onClick={() => add.mutate()}
        >
          {t("packs.trustKey")}
        </Button>
      </div>
    </div>
  );
}

export default function PackGallerySection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [url, setUrl] = useState("");
  const [staged, setStaged] = useState<PackSummary | null>(null);
  const { data: packs = [], isLoading } = useQuery({
    queryKey: queryKeys.packs.installed,
    queryFn: () => packsApi.list(),
  });

  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: queryKeys.packs.all });

  const previewUrl = useAppMutation({
    mutationFn: () => packsApi.previewUrl(url.trim()),
    onSuccess: setStaged,
    onError: (error) =>
      toast.error(t("packs.rejected"), {
        description: extractErrorMessage(error),
      }),
  });
  const previewFile = useAppMutation({
    mutationFn: () => packsApi.previewFile(),
    onSuccess: (pack) => pack && setStaged(pack),
    onError: (error) =>
      toast.error(t("packs.rejected"), {
        description: extractErrorMessage(error),
      }),
  });
  const install = useAppMutation({
    mutationFn: (sha256: string) => packsApi.install(sha256),
    onSuccess: async (pack) => {
      setStaged(null);
      setUrl("");
      await refresh();
      toast.success(t("packs.installed", { name: pack.name }));
    },
    onError: (error) =>
      toast.error(t("packs.installFailed"), {
        description: extractErrorMessage(error),
      }),
  });
  const uninstall = useAppMutation({
    mutationFn: (id: string) => packsApi.uninstall(id),
    onSuccess: refresh,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <div className="space-y-5" data-testid="pack-gallery">
      <div className="space-y-2">
        <Label className="text-sm">{t("packs.installFrom")}</Label>
        <div className="flex flex-wrap gap-2">
          <Input
            className="h-8 min-w-48 flex-1 text-xs"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://…/vendor.ccspack"
            aria-label={t("packs.url")}
          />
          <Button
            size="sm"
            variant="outline"
            className="h-8 gap-1 text-xs"
            disabled={!url.trim() || previewUrl.isPending}
            onClick={() => previewUrl.mutate()}
          >
            <Link2 className="h-3 w-3" />
            {t("packs.preview")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            className="h-8 gap-1 text-xs"
            disabled={previewFile.isPending}
            onClick={() => previewFile.mutate()}
          >
            <FileUp className="h-3 w-3" />
            {t("packs.fromFile")}
          </Button>
        </div>
        {staged && (
          <div className="space-y-2 rounded-lg border p-3">
            <PackPreviewCard pack={staged} />
            {staged.installedVersion && (
              <p className="text-xs text-muted-foreground">
                {t("packs.replaces", { version: staged.installedVersion })}
              </p>
            )}
            <div className="flex gap-2">
              <Button
                size="sm"
                className="h-8 text-xs"
                disabled={install.isPending}
                onClick={() => install.mutate(staged.sha256)}
              >
                {install.isPending ? t("packs.installing") : t("packs.install")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                className="h-8 text-xs"
                onClick={() => setStaged(null)}
              >
                {t("common.cancel")}
              </Button>
            </div>
          </div>
        )}
      </div>

      <div className="space-y-2">
        <h4 className="text-sm font-medium">{t("packs.installedTitle")}</h4>
        {!isLoading && packs.length === 0 && (
          <p className="text-xs text-muted-foreground">{t("packs.none")}</p>
        )}
        {packs.map((pack) => (
          <div
            key={pack.id}
            className="space-y-2 rounded-lg border p-3"
            data-testid="pack-installed"
          >
            <PackPreviewCard pack={pack} />
            <AttachScript pack={pack} />
            <Button
              size="sm"
              variant="ghost"
              className="h-7 gap-1 px-2 text-xs text-destructive"
              onClick={() => uninstall.mutate(pack.id)}
            >
              <Trash2 className="h-3 w-3" />
              {t("packs.uninstall")}
            </Button>
          </div>
        ))}
      </div>

      <VendorKeys />
    </div>
  );
}
