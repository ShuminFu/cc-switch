import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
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
import {
  PALETTE_GROUP_ORDER,
  buildPaletteActions,
  filterPaletteActions,
  type PaletteAction,
  type ProfilePaletteState,
  type ProxyPaletteState,
} from "./paletteActions";
import type { PaletteHost } from "./types";

const CURRENT_ID_KEY: Record<ProfileScope, keyof CurrentProfileIds> = {
  claude: "claude",
  "claude-desktop": "claudeDesktop",
  codex: "codex",
};

export interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  host: PaletteHost;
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
}: CommandPaletteProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");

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
          console.error("[CommandPalette] takeover failed", error),
        ),
    startServer: () =>
      void proxyStatus
        .startProxyServer()
        .catch((error: unknown) =>
          console.error("[CommandPalette] start proxy failed", error),
        ),
    stopServer: () =>
      void proxyStatus
        .stopWithRestore()
        .catch((error: unknown) =>
          console.error("[CommandPalette] stop proxy failed", error),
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

  const actions = buildPaletteActions(t, host, proxy, profiles);
  const visible = filterPaletteActions(actions, query);

  const grouped = useMemo(() => {
    const map = new Map<string, PaletteAction[]>();
    for (const action of visible) {
      const list = map.get(action.group) ?? [];
      list.push(action);
      map.set(action.group, list);
    }
    return PALETTE_GROUP_ORDER.filter((g) => map.has(g)).map(
      (g) => [g, map.get(g)!] as const,
    );
  }, [visible]);

  const runAction = (action: PaletteAction) => {
    onOpenChange(false);
    setQuery("");
    action.run();
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        zIndex="top"
        className="max-w-xl overflow-hidden p-0"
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
          label={t("palette.title")}
          className="[&_[cmdk-input-wrapper]]:h-12"
        >
          <CommandInput
            autoFocus
            value={query}
            onValueChange={setQuery}
            placeholder={t("palette.placeholder")}
            aria-label={t("palette.placeholder")}
          />
          <CommandList className="max-h-[420px]">
            <CommandEmpty>{t("palette.empty")}</CommandEmpty>
            {grouped.map(([group, items]) => (
              <CommandGroup key={group} heading={t(`palette.groups.${group}`)}>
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
          </CommandList>
          <div className="flex items-center justify-end gap-3 border-t border-border px-3 py-2 text-[11px] text-muted-foreground">
            <span>{t("palette.hintNavigate")}</span>
            <span>{t("palette.hintRun")}</span>
            <span>{t("palette.hintClose")}</span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
