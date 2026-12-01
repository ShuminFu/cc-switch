/**
 * Mini switcher window (CCS-729): a small always-on-top palette opened by
 * the global hotkey. A subset of the command palette: switch provider
 * (pinned and recent first, health dots), apply a profile to all apps,
 * toggle the local proxy. Enter runs, Escape (or losing focus) hides it.
 */
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Pin, PinOff, Undo2 } from "lucide-react";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { cn } from "@/lib/utils";
import { logError } from "@/lib/log";
import { queryKeys } from "@/lib/query/keys";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { useProxyEvents } from "@/hooks/useProxyEvents";
import {
  quickSwitchApi,
  type HealthDot,
  type QuickSwitchEntry,
} from "@/lib/api/quickSwitch";
import { profilesApi } from "@/lib/api/profiles";
import { proxyApi } from "@/lib/api/proxy";
import { undoSwitch } from "@/lib/undoSwitch";

const DOT_CLASS: Record<HealthDot, string> = {
  healthy: "bg-emerald-500",
  degraded: "bg-amber-500",
  down: "bg-red-500",
};

function matches(query: string, ...texts: string[]): boolean {
  const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const haystack = texts.join(" ").toLowerCase();
  return tokens.every((token) => haystack.includes(token));
}

export function MiniSwitcher() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  useProxyEvents();

  const entries = useQuery({
    queryKey: queryKeys.quickSwitch.entries,
    queryFn: () => quickSwitchApi.getEntries(),
  });
  const profiles = useQuery({
    queryKey: queryKeys.profiles,
    queryFn: () => profilesApi.list(),
  });
  const proxy = useQuery({
    queryKey: queryKeys.proxy.status,
    queryFn: () => proxyApi.getProxyStatus(),
  });

  const refresh = () =>
    void queryClient.invalidateQueries({
      queryKey: queryKeys.quickSwitch.entries,
    });
  useTauriEvent("provider-switched", refresh);
  useTauriEvent("profile-applied", refresh);
  useTauriEvent("provider-health-changed", refresh);

  const hide = () => {
    setQuery("");
    void quickSwitchApi
      .hideWindow()
      .catch((e) => logError("[MiniSwitcher] hide failed", e));
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        hide();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const run = (label: string, action: () => Promise<unknown>) => {
    hide();
    void action().catch((e) => logError(`[MiniSwitcher] ${label} failed`, e));
  };

  const togglePin = (entry: QuickSwitchEntry) =>
    void quickSwitchApi
      .setPinned(entry.appType, entry.providerId, !entry.pinned)
      .then(refresh)
      .catch((e) => logError("[MiniSwitcher] pin failed", e));

  const apps = useMemo(
    () =>
      (entries.data ?? [])
        .map((app) => ({
          ...app,
          entries: app.entries.filter((e) =>
            matches(query, e.name, t(`apps.${app.appType}`), e.providerId),
          ),
        }))
        .filter((app) => app.entries.length > 0),
    [entries.data, query, t],
  );
  const profileList = (profiles.data?.profiles ?? []).filter((p) =>
    matches(query, p.name, t("miniSwitcher.applyProfile", { name: p.name })),
  );
  const running = proxy.data?.running === true;
  const proxyLabel = running ? t("palette.stopProxy") : t("palette.startProxy");
  const showProxy = matches(query, proxyLabel, "proxy");
  // CCS-1305: undo the latest switch from here as well.
  const undoLabel = t("palette.undoLastSwitch");
  const showUndo = matches(query, undoLabel, "undo");

  return (
    <div className="flex h-screen flex-col overflow-hidden rounded-xl border border-border bg-background text-foreground">
      <Command
        shouldFilter={false}
        label={t("miniSwitcher.title")}
        className="flex h-full flex-col"
      >
        <CommandInput
          autoFocus
          value={query}
          onValueChange={setQuery}
          placeholder={t("miniSwitcher.placeholder")}
          aria-label={t("miniSwitcher.placeholder")}
        />
        <CommandList className="max-h-none flex-1">
          <CommandEmpty>{t("palette.empty")}</CommandEmpty>
          {apps.map((app) => (
            <CommandGroup key={app.appType} heading={t(`apps.${app.appType}`)}>
              {app.entries.map((entry) => (
                <CommandItem
                  key={`${entry.appType}:${entry.providerId}`}
                  value={`provider:${entry.appType}:${entry.providerId}`}
                  data-testid={`mini-entry-${entry.appType}-${entry.providerId}`}
                  data-section={entry.section}
                  onSelect={() =>
                    run("switch", () =>
                      quickSwitchApi.switchProvider(
                        entry.appType,
                        entry.providerId,
                      ),
                    )
                  }
                >
                  {entry.health ? (
                    <span
                      className={cn(
                        "h-2 w-2 shrink-0 rounded-full",
                        DOT_CLASS[entry.health],
                      )}
                      role="img"
                      aria-label={t(`miniSwitcher.health.${entry.health}`)}
                      title={t(`miniSwitcher.health.${entry.health}`)}
                    />
                  ) : (
                    <span className="h-2 w-2 shrink-0" />
                  )}
                  <span className="flex-1 truncate">{entry.name}</span>
                  {entry.section !== "other" && (
                    <span className="text-[10px] text-muted-foreground">
                      {t(`miniSwitcher.section.${entry.section}`)}
                    </span>
                  )}
                  {entry.isCurrent && (
                    <Check
                      className="text-primary"
                      aria-label={t("palette.current")}
                    />
                  )}
                  <button
                    type="button"
                    className="rounded p-0.5 text-muted-foreground hover:text-foreground"
                    aria-label={
                      entry.pinned
                        ? t("miniSwitcher.unpin", { name: entry.name })
                        : t("miniSwitcher.pin", { name: entry.name })
                    }
                    onClick={(event) => {
                      event.stopPropagation();
                      togglePin(entry);
                    }}
                    onPointerDown={(event) => event.stopPropagation()}
                  >
                    {entry.pinned ? (
                      <PinOff className="h-3.5 w-3.5" />
                    ) : (
                      <Pin className="h-3.5 w-3.5" />
                    )}
                  </button>
                </CommandItem>
              ))}
            </CommandGroup>
          ))}
          {showUndo && (
            <CommandGroup heading={t("miniSwitcher.history")}>
              <CommandItem
                value="history:undo"
                data-testid="mini-undo-last-switch"
                onSelect={() => run("undo", () => undoSwitch(queryClient))}
              >
                <Undo2 className="h-3.5 w-3.5" />
                <span className="flex-1 truncate">{undoLabel}</span>
              </CommandItem>
            </CommandGroup>
          )}
          {profileList.length > 0 && (
            <CommandGroup heading={t("palette.groups.profiles")}>
              {profileList.map((profile) => (
                <CommandItem
                  key={profile.id}
                  value={`profile:${profile.id}`}
                  onSelect={() =>
                    run("apply profile", () =>
                      quickSwitchApi.applyProfileToAllApps(profile.id),
                    )
                  }
                >
                  <span className="flex-1 truncate">
                    {t("miniSwitcher.applyProfile", { name: profile.name })}
                  </span>
                </CommandItem>
              ))}
            </CommandGroup>
          )}
          {showProxy && (
            <CommandGroup heading={t("palette.groups.proxy")}>
              <CommandItem
                value="proxy:toggle"
                onSelect={() =>
                  run("proxy toggle", () =>
                    running
                      ? proxyApi.stopProxyWithRestore()
                      : proxyApi.startProxyServer(),
                  )
                }
              >
                <span className="flex-1 truncate">{proxyLabel}</span>
                {running && (
                  <Check
                    className="text-primary"
                    aria-label={t("palette.current")}
                  />
                )}
              </CommandItem>
            </CommandGroup>
          )}
        </CommandList>
      </Command>
    </div>
  );
}

export default MiniSwitcher;
