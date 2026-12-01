import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Provider, VisibleApps } from "@/types";
import { profilesApi, type AppId } from "@/lib/api";
import type { ProfileScope } from "@/lib/api/profiles";
import { APP_IDS } from "@/config/appIds";
import { VIEW_IDS, VIEW_META, type View } from "@/components/app/views";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";
import { searchSettings } from "@/lib/settingsRegistry";
import { requestSettingsFocus } from "@/lib/settingsNavigation";

export interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  activeApp: AppId;
  visibleApps: VisibleApps;
  providers: Record<string, Provider>;
  currentProviderId: string;
  /** Views that make sense for the active app. */
  isViewAvailable: (view: View) => boolean;
  isProxyRunning: boolean;
  onNavigate: (view: View) => void;
  onSwitchApp: (app: AppId) => void;
  onSwitchProvider: (provider: Provider) => void;
  onAddProvider: () => void;
  onToggleProxy: () => void;
  onOpenSearch: () => void;
  onRunOnboarding: () => void;
  /**
   * AX-03: called after a quick action (switch provider, toggle the proxy,
   * activate a project) has run, so a palette opened by the global hotkey
   * can hide the window again.
   */
  onQuickActionDone?: () => void;
}

const PROFILE_SCOPES: ProfileScope[] = ["claude", "claude-desktop", "codex"];

/**
 * Keyboard-first palette (Ctrl/Cmd+K, UX-01): open any view, switch app or
 * provider, activate a project, toggle the proxy, copy the shell hook...
 * Built on cmdk, which provides fuzzy filtering and listbox semantics.
 */
export function CommandPalette({
  open,
  onOpenChange,
  activeApp,
  visibleApps,
  providers,
  currentProviderId,
  isViewAvailable,
  isProxyRunning,
  onNavigate,
  onSwitchApp,
  onSwitchProvider,
  onAddProvider,
  onToggleProxy,
  onOpenSearch,
  onRunOnboarding,
  onQuickActionDone,
}: CommandPaletteProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");

  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);

  const profileScope = (PROFILE_SCOPES as string[]).includes(activeApp)
    ? (activeApp as ProfileScope)
    : null;
  const { data: profiles } = useQuery({
    queryKey: ["profiles"],
    queryFn: () => profilesApi.list(),
    enabled: open && profileScope !== null,
  });

  const providerList = useMemo(
    () =>
      Object.values(providers).sort(
        (a, b) => (a.sortIndex ?? 0) - (b.sortIndex ?? 0),
      ),
    [providers],
  );

  const run = (action: () => void | Promise<void>, quick = false) => {
    onOpenChange(false);
    void Promise.resolve()
      .then(action)
      .catch((error) => toast.error(extractErrorMessage(error)))
      .finally(() => {
        if (quick) onQuickActionDone?.();
      });
  };

  // UX-16: deep links to individual settings.
  const settingResults = useMemo(
    () =>
      query.trim() ? searchSettings(query, (key) => t(key)).slice(0, 8) : [],
    [query, t],
  );

  const viewLabel = (view: View) =>
    view === "providers"
      ? t("ux.palette.viewProviders")
      : t(VIEW_META[view].titleKey ?? view);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-xl overflow-hidden p-0" zIndex="top">
        <DialogTitle className="sr-only">{t("ux.palette.title")}</DialogTitle>
        <DialogDescription className="sr-only">
          {t("ux.palette.description")}
        </DialogDescription>
        <Command label={t("ux.palette.title")} loop>
          <CommandInput
            value={query}
            onValueChange={setQuery}
            placeholder={t("ux.palette.placeholder")}
            aria-label={t("ux.palette.placeholder")}
          />
          <CommandList className="max-h-[420px]">
            <CommandEmpty>{t("ux.palette.empty")}</CommandEmpty>

            <CommandGroup heading={t("ux.palette.groupActions")}>
              <CommandItem onSelect={() => run(onAddProvider)}>
                {t("ux.palette.addProvider")}
              </CommandItem>
              <CommandItem onSelect={() => run(onOpenSearch)}>
                {t("ux.palette.searchEverything")}
              </CommandItem>
              <CommandItem onSelect={() => run(onToggleProxy, true)}>
                {isProxyRunning
                  ? t("ux.palette.stopProxy")
                  : t("ux.palette.startProxy")}
              </CommandItem>
              <CommandItem
                onSelect={() =>
                  run(async () => {
                    await copyText(await profilesApi.hookScript("bash"));
                    toast.success(t("ux.palette.hookCopied"));
                  })
                }
              >
                {t("ux.palette.copyHook")}
              </CommandItem>
              <CommandItem onSelect={() => run(onRunOnboarding)}>
                {t("ux.palette.runOnboarding")}
              </CommandItem>
            </CommandGroup>

            <CommandGroup heading={t("ux.palette.groupViews")}>
              {VIEW_IDS.filter(isViewAvailable).map((view) => (
                <CommandItem
                  key={view}
                  value={`view ${view} ${viewLabel(view)}`}
                  onSelect={() => run(() => onNavigate(view))}
                >
                  {t("ux.palette.open", { name: viewLabel(view) })}
                </CommandItem>
              ))}
            </CommandGroup>

            {settingResults.length > 0 && (
              <CommandGroup heading={t("settings.search.paletteGroup")}>
                {settingResults.map((result) => (
                  <CommandItem
                    key={result.entry.id}
                    value={`setting ${result.entry.id} ${result.label} ${result.path}`}
                    onSelect={() =>
                      run(() => requestSettingsFocus(result.entry.id))
                    }
                  >
                    <span className="truncate">{result.label}</span>
                    <span className="ml-auto truncate pl-2 text-xs text-muted-foreground">
                      {result.path}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            )}

            {providerList.length > 0 && (
              <CommandGroup
                heading={t("ux.palette.groupProviders", {
                  app: t(`apps.${activeApp}`),
                })}
              >
                {providerList.map((provider) => (
                  <CommandItem
                    key={provider.id}
                    value={`provider ${provider.id} ${provider.name} ${(provider.meta?.tags ?? []).join(" ")}`}
                    disabled={provider.id === currentProviderId}
                    onSelect={() =>
                      run(() => {
                        onNavigate("providers");
                        onSwitchProvider(provider);
                      }, true)
                    }
                  >
                    {t("ux.palette.switchTo", { name: provider.name })}
                    {provider.id === currentProviderId && (
                      <span className="ml-auto text-xs text-muted-foreground">
                        {t("ux.palette.current")}
                      </span>
                    )}
                  </CommandItem>
                ))}
              </CommandGroup>
            )}

            <CommandGroup heading={t("ux.palette.groupApps")}>
              {APP_IDS.filter(
                (app) => visibleApps[app] && app !== activeApp,
              ).map((app) => (
                <CommandItem
                  key={app}
                  value={`app ${app} ${t(`apps.${app}`)}`}
                  onSelect={() => run(() => onSwitchApp(app))}
                >
                  {t("ux.palette.switchApp", { app: t(`apps.${app}`) })}
                </CommandItem>
              ))}
            </CommandGroup>

            {profileScope && (profiles?.profiles.length ?? 0) > 0 && (
              <CommandGroup heading={t("ux.palette.groupProjects")}>
                {profiles?.profiles.map((profile) => (
                  <CommandItem
                    key={profile.id}
                    value={`project ${profile.id} ${profile.name}`}
                    onSelect={() =>
                      run(async () => {
                        await profilesApi.apply(profile.id, profileScope);
                        await queryClient.invalidateQueries();
                        toast.success(
                          t("ux.palette.projectActivated", {
                            name: profile.name,
                          }),
                        );
                      }, true)
                    }
                  >
                    {t("ux.palette.activateProject", { name: profile.name })}
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
