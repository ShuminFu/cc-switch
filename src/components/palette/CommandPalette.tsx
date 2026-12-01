import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Check } from "lucide-react";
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
import { useProxyStatus } from "@/hooks/useProxyStatus";
import {
  useApplyProfileMutation,
  useProfilesQuery,
} from "@/lib/query/profiles";
import { APP_PROFILE_SCOPE } from "@/components/profiles/scope";
import type { CurrentProfileIds, ProfileScope } from "@/lib/api/profiles";
import { formatShortcut, getShortcut } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";
import {
  PALETTE_GROUP_ORDER,
  buildPaletteActions,
  filterPaletteActions,
  type PaletteAction,
  type ProfilePaletteState,
  type ProxyPaletteState,
} from "./paletteActions";
import type { PaletteHost, PaletteMode } from "./types";
import {
  useGlobalSearch,
  type PromptSearchData,
  type ProviderSearchData,
  type SessionSearchData,
} from "./useGlobalSearch";
import {
  SEARCH_RESULT_TYPES,
  type SearchDocument,
} from "@/lib/search/globalSearch";
import type { AppId } from "@/lib/api";
import { logError } from "@/lib/log";
import { undoSwitch } from "@/lib/undoSwitch";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Queries shorter than this only match commands. */
const MIN_SEARCH_LENGTH = 2;

const CURRENT_ID_KEY: Record<ProfileScope, keyof CurrentProfileIds> = {
  claude: "claude",
  "claude-desktop": "claudeDesktop",
  codex: "codex",
};

export interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  host: PaletteHost;
  /** "search" shows only global search results (Ctrl/Cmd+Shift+F, CCS-726). */
  mode?: PaletteMode;
}

/**
 * Command palette (Ctrl/Cmd+K, CCS-725): every primary action of the app
 * shell — switch provider/app/profile, toggle the proxy, open any view or
 * settings tab and the header actions of the panels. Loaded on demand.
 */
export default function CommandPalette({
  open,
  onOpenChange,
  host,
  mode = "commands",
}: CommandPaletteProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState("");
  const searchActive = query.trim().length >= MIN_SEARCH_LENGTH;
  const { results, isSearchingTranscripts } = useGlobalSearch(
    t,
    query,
    host.visibleApps,
    open,
  );

  const queryClient = useQueryClient();
  const proxyStatus = useProxyStatus();
  const { data: profilesData } = useProfilesQuery();
  const applyProfile = useApplyProfileMutation();

  const proxy: ProxyPaletteState = {
    isRunning: proxyStatus.isRunning,
    takeoverEnabled: proxyStatus.takeoverStatus?.[host.activeApp] ?? false,
    setTakeover: (enabled) =>
      void proxyStatus
        .setTakeoverForApp({ appType: host.activeApp, enabled })
        .catch((error: unknown) =>
          logError("[CommandPalette] takeover failed", error),
        ),
    startServer: () =>
      void proxyStatus
        .startProxyServer()
        .catch((error: unknown) =>
          logError("[CommandPalette] start proxy failed", error),
        ),
    stopServer: () =>
      void proxyStatus
        .stopWithRestore()
        .catch((error: unknown) =>
          logError("[CommandPalette] stop proxy failed", error),
        ),
  };

  const scope = APP_PROFILE_SCOPE[host.activeApp];
  const profiles: ProfilePaletteState = {
    scope,
    profiles: profilesData?.profiles ?? [],
    currentId: scope
      ? (profilesData?.currentIds?.[CURRENT_ID_KEY[scope]] ?? null)
      : null,
    apply: (id) => scope && applyProfile.mutate({ id, scope }),
  };

  const undoLastSwitch = () =>
    void undoSwitch(queryClient)
      .then((result) =>
        result
          ? toast.success(t("notifications.switchUndone"))
          : toast.info(t("notifications.nothingToUndo")),
      )
      .catch((error: unknown) =>
        toast.error(
          t("notifications.undoFailed", { error: extractErrorMessage(error) }),
        ),
      );

  const actions = buildPaletteActions(t, host, proxy, profiles, undoLastSwitch);
  const visible = mode === "search" ? [] : filterPaletteActions(actions, query);

  const groupMap = new Map<string, PaletteAction[]>();
  for (const action of visible) {
    const list = groupMap.get(action.group) ?? [];
    list.push(action);
    groupMap.set(action.group, list);
  }
  const grouped = PALETTE_GROUP_ORDER.filter((g) => groupMap.has(g)).map(
    (g) => [g, groupMap.get(g)!] as const,
  );

  const runAction = (action: PaletteAction) => {
    onOpenChange(false);
    setQuery("");
    action.run();
  };

  const openResult = (doc: SearchDocument) => {
    onOpenChange(false);
    setQuery("");
    switch (doc.type) {
      case "provider": {
        const { app } = doc.data as ProviderSearchData;
        host.setActiveApp(app);
        host.navigate("providers");
        break;
      }
      case "session": {
        const { session, key } = doc.data as SessionSearchData;
        host.openSession(key, session.providerId);
        break;
      }
      case "prompt": {
        const { app } = doc.data as PromptSearchData;
        host.setActiveApp(app as AppId);
        host.navigate("prompts");
        break;
      }
      case "skill":
        host.navigate("skills");
        break;
      case "mcp":
        host.navigate("mcp");
        break;
    }
  };

  const searchGroups = searchActive
    ? SEARCH_RESULT_TYPES.filter((type) => results[type]?.length).map(
        (type) => [type, results[type]!] as const,
      )
    : [];
  const selectedDoc = selected.startsWith("search:")
    ? searchGroups
        .flatMap(([, docs]) => docs)
        .find((doc) => `search:${doc.type}:${doc.id}` === selected)
    : undefined;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        zIndex="top"
        className={cn(
          "overflow-hidden p-0",
          searchGroups.length > 0 ? "max-w-3xl" : "max-w-xl",
        )}
        data-testid="command-palette"
        onInteractOutside={() => onOpenChange(false)}
        // The chosen command decides where focus goes (e.g. a new view);
        // restoring it could land on a tab trigger and re-select that tab.
        onCloseAutoFocus={(event) => event.preventDefault()}
      >
        <DialogTitle className="sr-only">{t("palette.title")}</DialogTitle>
        <DialogDescription className="sr-only">
          {t("palette.description")}
        </DialogDescription>
        <Command
          shouldFilter={false}
          value={selected}
          onValueChange={setSelected}
          label={t("palette.title")}
          className="[&_[cmdk-input-wrapper]]:h-12"
        >
          <CommandInput
            autoFocus
            value={query}
            onValueChange={setQuery}
            placeholder={
              mode === "search"
                ? t("palette.searchPlaceholder")
                : t("palette.placeholder")
            }
            aria-label={
              mode === "search"
                ? t("palette.searchPlaceholder")
                : t("palette.placeholder")
            }
          />
          <div className="flex min-h-0">
            <CommandList className="max-h-[420px] flex-1">
              <CommandEmpty>
                {mode === "search" && !searchActive
                  ? t("palette.searchHint")
                  : t("palette.empty")}
              </CommandEmpty>
              {grouped.map(([group, items]) => (
                <CommandGroup
                  key={group}
                  heading={t(`palette.groups.${group}`)}
                >
                  {items.map((action) => (
                    <CommandItem
                      key={action.id}
                      value={action.id}
                      onSelect={() => runAction(action)}
                      data-action-id={action.id}
                    >
                      <span className="flex-1 truncate">{action.label}</span>
                      {action.active && (
                        <Check
                          className="text-primary"
                          aria-label={t("palette.current")}
                        />
                      )}
                      {action.shortcut && (
                        <kbd className="ml-2 rounded border border-border bg-muted px-1.5 text-[10px] text-muted-foreground">
                          {formatShortcut(getShortcut(action.shortcut).keys[0])}
                        </kbd>
                      )}
                    </CommandItem>
                  ))}
                </CommandGroup>
              ))}
              {searchGroups.map(([type, docs]) => (
                <CommandGroup
                  key={`search-${type}`}
                  heading={t(`palette.searchGroups.${type}`)}
                >
                  {docs.map((doc) => (
                    <CommandItem
                      key={`${type}:${doc.id}`}
                      value={`search:${type}:${doc.id}`}
                      onSelect={() => openResult(doc)}
                      data-result-type={type}
                      data-result-id={doc.id}
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate">{doc.title}</span>
                        {doc.subtitle && (
                          <span className="block truncate text-xs text-muted-foreground">
                            {doc.subtitle}
                          </span>
                        )}
                      </span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              ))}
            </CommandList>
            {selectedDoc && (
              <aside
                className="hidden w-72 shrink-0 border-l border-border p-4 text-sm sm:block"
                aria-label={t("palette.preview")}
                data-testid="search-preview"
              >
                <p className="text-xs font-medium uppercase text-muted-foreground">
                  {t(`palette.searchGroups.${selectedDoc.type}`)}
                </p>
                <h3 className="mt-1 break-words font-semibold">
                  {selectedDoc.title}
                </h3>
                {selectedDoc.subtitle && (
                  <p className="mt-1 break-words text-xs text-muted-foreground">
                    {selectedDoc.subtitle}
                  </p>
                )}
                <p className="mt-3 line-clamp-[12] whitespace-pre-wrap break-words text-xs">
                  {selectedDoc.preview || t("palette.previewEmpty")}
                </p>
              </aside>
            )}
          </div>
          <div className="flex items-center justify-end gap-3 border-t border-border px-3 py-2 text-[11px] text-muted-foreground">
            {isSearchingTranscripts && (
              <span className="mr-auto" role="status">
                {t("palette.searchingTranscripts")}
              </span>
            )}
            <span>{t("palette.hintNavigate")}</span>
            <span>{t("palette.hintRun")}</span>
            <span>{t("palette.hintClose")}</span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
