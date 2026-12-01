import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { settingsApi } from "@/lib/api";
import {
  teamSyncApi,
  type BundlePreview,
  type TeamSubscription,
} from "@/lib/api/teamSync";
import { collabApi } from "@/lib/api/collab";
import { extractErrorMessage } from "@/utils/errorUtils";
import { TeamPolicySection } from "./TeamPolicySection";
import { TeamSigningSection } from "./TeamSigningSection";
import {
  BundlePreviewDialog,
  type BundleApplyRequest,
} from "./BundlePreviewDialog";

const KEY = ["teamSubscriptions"] as const;

/**
 * TS-03: subscribe to signed team bundles (providers without secrets, MCP
 * servers, skill repositories, prompts, profiles) and apply updates after
 * reviewing a diff.
 */
export function TeamBundlesSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: subs } = useQuery({
    queryKey: KEY,
    queryFn: teamSyncApi.listSubscriptions,
  });
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [publicKey, setPublicKey] = useState("");
  const [preview, setPreview] = useState<{
    sub: TeamSubscription;
    preview: BundlePreview;
  } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [exportTeam, setExportTeam] = useState("");
  const [exportVersion, setExportVersion] = useState(1);

  const subscribe = useMutation({
    mutationFn: () => teamSyncApi.subscribe(name, url, publicKey),
    onSuccess: async () => {
      setName("");
      setUrl("");
      setPublicKey("");
      toast.success(t("teamSync.team.subscribed"));
      await queryClient.invalidateQueries({ queryKey: KEY });
    },
    meta: { toastOnError: true },
  });

  const check = async (sub: TeamSubscription) => {
    setBusy(sub.id);
    try {
      setPreview({ sub, preview: await teamSyncApi.previewBundle(sub.id) });
    } catch (error) {
      toast.error(
        t("teamSync.team.checkFailed", { error: extractErrorMessage(error) }),
      );
    } finally {
      setBusy(null);
    }
  };

  const apply = async (req: BundleApplyRequest) => {
    if (!preview) return;
    setBusy(preview.sub.id);
    try {
      const result = await teamSyncApi.applyBundle(
        preview.sub.id,
        preview.preview.bundleVersion,
        req.selected,
        req.secrets,
        req.overrides,
      );
      setPreview(null);
      if (result.errors.length > 0) {
        toast.warning(
          t("teamSync.team.appliedWithErrors", {
            count: result.applied.length + result.removed.length,
            errors: result.errors.join("; "),
          }),
        );
      } else {
        toast.success(
          t("teamSync.team.applied", {
            count: result.applied.length + result.removed.length,
          }),
        );
      }
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(null);
    }
  };

  const checkAll = async () => {
    setBusy("all");
    try {
      queryClient.setQueryData(KEY, await collabApi.checkUpdates());
      toast.success(t("teamSync.team.checkedAll"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(null);
    }
  };

  const remove = async (sub: TeamSubscription) => {
    try {
      await teamSyncApi.unsubscribe(sub.id);
      // CL-02: unsubscribing unlocks the team's policy items.
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const exportBundle = async () => {
    try {
      const path = await settingsApi.saveFileDialog(
        `${exportTeam || "team"}-bundle.json`,
      );
      if (!path) return;
      await teamSyncApi.exportBundle(exportTeam, exportVersion, path);
      toast.success(t("teamSync.team.exported", { path }));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  return (
    <section className="space-y-4">
      <p className="text-sm text-muted-foreground">
        {t("teamSync.team.description")}
      </p>

      <ul className="space-y-2" aria-label={t("teamSync.team.subscriptions")}>
        {(subs ?? []).length === 0 && (
          <li className="text-xs text-muted-foreground">
            {t("teamSync.team.none")}
          </li>
        )}
        {(subs ?? []).map((sub) => (
          <li
            key={sub.id}
            className="flex flex-wrap items-center gap-2 rounded-lg border border-border/60 p-3"
          >
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">{sub.name}</p>
              <p className="truncate text-xs text-muted-foreground">
                {sub.url}
              </p>
              <p className="text-xs text-muted-foreground">
                {sub.bundleVersion != null
                  ? t("teamSync.team.version", { version: sub.bundleVersion })
                  : t("teamSync.team.notApplied")}
              </p>
              {sub.availableVersion != null && (
                <p
                  className="text-xs font-medium text-blue-600 dark:text-blue-400"
                  data-testid="team-update-available"
                >
                  {t("teamSync.team.updateAvailable", {
                    version: sub.availableVersion,
                  })}
                </p>
              )}
              {sub.policy && (
                <p className="text-xs text-violet-600 dark:text-violet-400">
                  {t("teamSync.policy.active")}
                </p>
              )}
            </div>
            <Button
              size="sm"
              disabled={busy === sub.id}
              onClick={() => void check(sub)}
            >
              {t("teamSync.team.check")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => void remove(sub)}
            >
              {t("teamSync.team.unsubscribe")}
            </Button>
          </li>
        ))}
      </ul>
      {(subs ?? []).length > 0 && (
        <Button
          size="sm"
          variant="outline"
          disabled={busy !== null}
          onClick={() => void checkAll()}
        >
          {t("teamSync.team.checkAll")}
        </Button>
      )}

      <TeamPolicySection />

      <form
        className="space-y-2 rounded-lg border border-border/60 p-3"
        onSubmit={(e) => {
          e.preventDefault();
          subscribe.mutate();
        }}
      >
        <h4 className="text-sm font-medium">{t("teamSync.team.add")}</h4>
        <Input
          aria-label={t("teamSync.team.name")}
          placeholder={t("teamSync.team.name")}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Input
          aria-label={t("teamSync.team.url")}
          placeholder="https://example.com/team-bundle.json"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
        />
        <Textarea
          aria-label={t("teamSync.team.publicKey")}
          placeholder={t("teamSync.team.publicKey")}
          className="font-mono text-xs"
          rows={2}
          value={publicKey}
          onChange={(e) => setPublicKey(e.target.value)}
        />
        <p className="text-xs text-muted-foreground">
          {t("teamSync.team.signatureHint")}
        </p>
        <Button
          type="submit"
          size="sm"
          disabled={!url.trim() || !publicKey.trim() || subscribe.isPending}
        >
          {t("teamSync.team.subscribe")}
        </Button>
      </form>

      <div className="space-y-2 rounded-lg border border-border/60 p-3">
        <h4 className="text-sm font-medium">
          {t("teamSync.team.exportTitle")}
        </h4>
        <p className="text-xs text-muted-foreground">
          {t("teamSync.team.exportDescription")}
        </p>
        <div className="flex flex-wrap gap-2">
          <Input
            className="h-8 w-48 text-xs"
            aria-label={t("teamSync.team.teamName")}
            placeholder={t("teamSync.team.teamName")}
            value={exportTeam}
            onChange={(e) => setExportTeam(e.target.value)}
          />
          <Input
            type="number"
            min={1}
            className="h-8 w-24 text-xs"
            aria-label={t("teamSync.team.bundleVersion")}
            value={exportVersion}
            onChange={(e) =>
              setExportVersion(Math.max(1, Number(e.target.value) || 1))
            }
          />
          <Button
            size="sm"
            variant="outline"
            disabled={!exportTeam.trim()}
            onClick={() => void exportBundle()}
          >
            {t("teamSync.team.export")}
          </Button>
        </div>
      </div>

      <TeamSigningSection />

      <BundlePreviewDialog
        preview={preview?.preview ?? null}
        overrides={preview?.sub.overrides ?? []}
        busy={busy !== null}
        onApply={(req) => void apply(req)}
        onCancel={() => setPreview(null)}
      />
    </section>
  );
}
