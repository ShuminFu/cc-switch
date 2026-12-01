import { useTranslation } from "react-i18next";
import {
  AppWindow,
  Check,
  Keyboard,
  Settings,
  Stethoscope,
  Zap,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import type { AppId } from "@/lib/api/types";
import { isMac } from "@/lib/platform";
import { APP_PRODUCT_NAMES } from "@/config/appLabels";
import {
  SETTINGS_SEARCH_INDEX,
  type SettingsSearchEntry,
} from "@/components/settings/settingsSearchIndex";

export interface PaletteProvider {
  id: string;
  name: string;
}

interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  apps: readonly AppId[];
  activeApp: AppId;
  providers: readonly PaletteProvider[];
  currentProviderId: string;
  onSwitchApp: (app: AppId) => void;
  onSwitchProvider: (providerId: string) => void;
  onOpenSettings: (entry: SettingsSearchEntry) => void;
  onRunHealthCheck: () => void;
  onShowShortcuts: () => void;
}

/**
 * FEAT-14: Ctrl/Cmd+K command palette — switch provider or app, open a
 * settings section, run the health check. Typing filters every group, so
 * "switch to provider X" is Ctrl+K, a few letters, Enter.
 */
export function CommandPalette({
  open,
  onOpenChange,
  apps,
  activeApp,
  providers,
  currentProviderId,
  onSwitchApp,
  onSwitchProvider,
  onOpenSettings,
  onRunHealthCheck,
  onShowShortcuts,
}: CommandPaletteProps) {
  const { t } = useTranslation();
  const run = (action: () => void) => {
    onOpenChange(false);
    action();
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-lg overflow-hidden p-0">
        <DialogTitle className="sr-only">{t("palette.title")}</DialogTitle>
        <DialogDescription className="sr-only">
          {t("palette.description")}
        </DialogDescription>
        <Command
          label={t("palette.title")}
          className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:text-muted-foreground"
        >
          <CommandInput placeholder={t("palette.placeholder")} />
          <CommandList className="max-h-[360px]">
            <CommandEmpty>{t("palette.empty")}</CommandEmpty>
            {providers.length > 0 && (
              <CommandGroup
                heading={t("palette.providers", {
                  app: APP_PRODUCT_NAMES[activeApp],
                })}
              >
                {providers.map((p) => (
                  <CommandItem
                    key={p.id}
                    value={`provider:${p.id}`}
                    keywords={[p.name]}
                    onSelect={() => run(() => onSwitchProvider(p.id))}
                  >
                    <Zap className="mr-2 h-4 w-4 shrink-0 opacity-70" />
                    <span className="truncate">{p.name}</span>
                    {p.id === currentProviderId && (
                      <Check
                        className="ml-auto h-4 w-4 shrink-0"
                        aria-label={t("palette.current")}
                      />
                    )}
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
            <CommandGroup heading={t("palette.apps")}>
              {apps.map((app, i) => (
                <CommandItem
                  key={app}
                  value={`app:${app}`}
                  keywords={[APP_PRODUCT_NAMES[app]]}
                  onSelect={() => run(() => onSwitchApp(app))}
                >
                  <AppWindow className="mr-2 h-4 w-4 shrink-0 opacity-70" />
                  {APP_PRODUCT_NAMES[app]}
                  {i < 9 && (
                    <span className="ml-auto text-xs text-muted-foreground">
                      {t("palette.appShortcut", {
                        mod: isMac() ? "⌘" : "Ctrl",
                        n: i + 1,
                      })}
                    </span>
                  )}
                </CommandItem>
              ))}
            </CommandGroup>
            <CommandGroup heading={t("palette.actions")}>
              <CommandItem
                value="action:health"
                keywords={[t("settings.health.title")]}
                onSelect={() => run(onRunHealthCheck)}
              >
                <Stethoscope className="mr-2 h-4 w-4 shrink-0 opacity-70" />
                {t("palette.runHealthCheck")}
              </CommandItem>
              <CommandItem
                value="action:shortcuts"
                keywords={[t("shortcuts.title")]}
                onSelect={() => run(onShowShortcuts)}
              >
                <Keyboard className="mr-2 h-4 w-4 shrink-0 opacity-70" />
                {t("shortcuts.title")}
              </CommandItem>
            </CommandGroup>
            <CommandGroup heading={t("palette.settings")}>
              {SETTINGS_SEARCH_INDEX.map((entry) => (
                <CommandItem
                  key={entry.id}
                  value={`settings:${entry.id}`}
                  keywords={[
                    t(entry.titleKey),
                    ...(entry.extraKeys ?? []).map((k) => t(k)),
                  ]}
                  onSelect={() => run(() => onOpenSettings(entry))}
                >
                  <Settings className="mr-2 h-4 w-4 shrink-0 opacity-70" />
                  {t(entry.titleKey)}
                </CommandItem>
              ))}
            </CommandGroup>
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
