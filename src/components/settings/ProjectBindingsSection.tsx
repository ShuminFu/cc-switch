/**
 * Per-project providers (CCS-717): bind a directory to a provider, either
 * written into the project's own config files (sessions there use it while
 * other projects use another provider) or switched to when a session starts
 * in that directory.
 */
import { useState } from "react";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AlertTriangle, FolderOpen, Trash2 } from "lucide-react";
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
import { providersApi, settingsApi, type AppId } from "@/lib/api";
import type { ProjectBindingMode } from "@/lib/api/providers";
import { queryKeys } from "@/lib/query/keys";
import { providersListOptions } from "@/lib/query/queries";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ProjectBindReviewDialog } from "./ProjectBindReviewDialog";
import { extractErrorCode, extractErrorMessage } from "@/utils/errorUtils";

const LOCAL_APPS: AppId[] = ["claude", "codex", "gemini"];
const AUTO_APPS: AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

export function ProjectBindingsSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [mode, setMode] = useState<ProjectBindingMode>("projectLocal");
  const [app, setApp] = useState<AppId>("claude");
  const [providerId, setProviderId] = useState("");
  const [path, setPath] = useState("");

  const bindings = useQuery({
    queryKey: queryKeys.projectBindings,
    queryFn: () => providersApi.listProjectBindings(),
  });
  const providers = useQuery(providersListOptions(app));

  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: queryKeys.projectBindings });

  // CCS-908: the target file is in a git work tree and not ignored.
  const [gitConsent, setGitConsent] = useState(false);
  // CCS-1303: the binding is reviewed with its dry run before it is made.
  const [reviewing, setReviewing] = useState(false);
  const bind = useAppMutation({
    mutationFn: (excludeFromGit: boolean) =>
      providersApi.bindProjectProvider(
        path.trim(),
        app,
        providerId,
        mode,
        excludeFromGit,
      ),
    onSuccess: async () => {
      setReviewing(false);
      toast.success(t("projectBindings.bound"));
      setPath("");
      await refresh();
    },
    onError: (error) => {
      setReviewing(false);
      if (extractErrorCode(error) === "project_local.not_git_ignored") {
        setGitConsent(true);
        return;
      }
      toast.error(extractErrorMessage(error));
    },
  });
  const unbind = useAppMutation({
    mutationFn: ({ path, app }: { path: string; app: AppId }) =>
      providersApi.unbindProjectProvider(path, app),
    onSuccess: refresh,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  // CCS-1020: a binding whose provider no longer exists is stale.
  const boundApps = [
    ...new Set((bindings.data ?? []).map((b) => b.app as AppId)),
  ];
  const boundProviders = useQueries({
    queries: boundApps.map((id) => providersListOptions(id)),
  });
  const providerName = (app: string, id: string): string | null | undefined => {
    const index = boundApps.indexOf(app as AppId);
    const list = index >= 0 ? boundProviders[index]?.data : undefined;
    if (!list) return undefined;
    return list.providers[id]?.name ?? null;
  };

  const apps = mode === "projectLocal" ? LOCAL_APPS : AUTO_APPS;
  const providerList = Object.values(providers.data?.providers ?? {});

  return (
    <div className="space-y-3" data-settings-anchor="projectBindings">
      <div className="space-y-1">
        <Label>{t("settings.lifecycle.projects")}</Label>
        <p className="text-xs text-muted-foreground">
          {t("settings.lifecycle.projectsHint")}
        </p>
      </div>

      <div className="grid gap-2 sm:grid-cols-2">
        <Select
          value={mode}
          onValueChange={(value) => {
            const next = value as ProjectBindingMode;
            setMode(next);
            if (next === "projectLocal" && !LOCAL_APPS.includes(app)) {
              setApp("claude");
              setProviderId("");
            }
          }}
        >
          <SelectTrigger aria-label={t("projectBindings.mode")}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="projectLocal">
              {t("projectBindings.projectLocal")}
            </SelectItem>
            <SelectItem value="autoSwitch">
              {t("projectBindings.autoSwitch")}
            </SelectItem>
          </SelectContent>
        </Select>
        <Select
          value={app}
          onValueChange={(value) => {
            setApp(value as AppId);
            setProviderId("");
          }}
        >
          <SelectTrigger aria-label={t("projectBindings.app")}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {apps.map((id) => (
              <SelectItem key={id} value={id}>
                {t(`apps.${id}`)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select value={providerId} onValueChange={setProviderId}>
          <SelectTrigger aria-label={t("projectBindings.provider")}>
            <SelectValue placeholder={t("projectBindings.provider")} />
          </SelectTrigger>
          <SelectContent>
            {providerList.map((provider) => (
              <SelectItem key={provider.id} value={provider.id}>
                {provider.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <div className="flex gap-1">
          <Input
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder={t("projectBindings.directory")}
            aria-label={t("projectBindings.directory")}
          />
          <Button
            type="button"
            variant="outline"
            size="icon"
            aria-label={t("projectBindings.browse")}
            onClick={async () => {
              const picked = await settingsApi.pickDirectory(path || undefined);
              if (picked) setPath(picked);
            }}
          >
            <FolderOpen className="h-4 w-4" />
          </Button>
        </div>
      </div>
      <p className="text-xs text-muted-foreground">
        {t(
          mode === "projectLocal"
            ? "projectBindings.projectLocalHint"
            : "projectBindings.autoSwitchHint",
        )}
      </p>
      <Button
        size="sm"
        disabled={!providerId || !path.trim() || bind.isPending}
        onClick={() => setReviewing(true)}
      >
        {t("projectBindings.bind")}
      </Button>

      <ul className="space-y-1">
        {(bindings.data ?? []).map((binding) => {
          const name = providerName(binding.app, binding.providerId);
          const stale = name === null;
          return (
            <li
              key={`${binding.app}:${binding.path}`}
              data-testid="project-binding"
              data-stale={stale ? "true" : undefined}
              className="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2 text-sm"
            >
              <div className="min-w-0">
                <p className="truncate font-mono text-xs">{binding.path}</p>
                <p className="text-xs text-muted-foreground">
                  {t(`apps.${binding.app}`)} · {name ?? binding.providerId} ·{" "}
                  {t(
                    binding.mode === "projectLocal"
                      ? "projectBindings.projectLocal"
                      : "projectBindings.autoSwitch",
                  )}
                </p>
                {stale && (
                  <p className="flex items-center gap-1 text-xs text-destructive">
                    <AlertTriangle className="h-3 w-3" />
                    {t("projectBindings.stale")}
                  </p>
                )}
              </div>
              <Button
                size="icon"
                variant="ghost"
                aria-label={t("projectBindings.unbind")}
                onClick={() =>
                  unbind.mutate({
                    path: binding.path,
                    app: binding.app as AppId,
                  })
                }
              >
                <Trash2 className="h-4 w-4" />
              </Button>
            </li>
          );
        })}
      </ul>

      <ProjectBindReviewDialog
        binding={
          reviewing ? { path: path.trim(), app, providerId, mode } : null
        }
        busy={bind.isPending}
        onConfirm={() => bind.mutate(false)}
        onCancel={() => setReviewing(false)}
      />

      <ConfirmDialog
        isOpen={gitConsent}
        variant="info"
        title={t("projectBindings.gitExcludeTitle")}
        message={t("projectBindings.gitExcludeMessage")}
        confirmText={t("projectBindings.gitExcludeConfirm")}
        onConfirm={() => {
          setGitConsent(false);
          bind.mutate(true);
        }}
        onCancel={() => setGitConsent(false)}
      />
    </div>
  );
}
