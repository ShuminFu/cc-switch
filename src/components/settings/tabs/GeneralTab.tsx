/** Settings → General (CCS-1209): saved as soon as a value changes. */
import { m } from "framer-motion";
import { LanguageSettings } from "@/components/settings/LanguageSettings";
import { ThemeSettings } from "@/components/settings/ThemeSettings";
import { WindowSettings } from "@/components/settings/WindowSettings";
import { AppVisibilitySettings } from "@/components/settings/AppVisibilitySettings";
import { SkillStorageLocationSettings } from "@/components/settings/SkillStorageLocationSettings";
import { SkillSyncMethodSettings } from "@/components/settings/SkillSyncMethodSettings";
import { TerminalSettings } from "@/components/settings/TerminalSettings";
import { DesktopNotificationSettings } from "@/components/settings/DesktopNotificationSettings";
import { MiniSwitcherHotkeySettings } from "@/components/settings/MiniSwitcherHotkeySettings";
import { CodexAuthSettings } from "@/components/settings/CodexAuthSettings";
import { useInstalledSkills } from "@/hooks/useSkills";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { SettingsTabProps } from "./types";

export default function GeneralTab({
  settings,
  onAutoSave,
  updateSettings,
}: SettingsTabProps & {
  updateSettings: (updates: Partial<SettingsFormState>) => void;
}) {
  const { data: installedSkills } = useInstalledSkills();
  return (
    <m.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.3 }}
      className="space-y-6"
    >
      <LanguageSettings
        value={settings.language}
        onChange={(lang) => onAutoSave({ language: lang })}
      />
      <ThemeSettings />
      <AppVisibilitySettings settings={settings} onChange={onAutoSave} />
      <SkillStorageLocationSettings
        value={settings.skillStorageLocation ?? "cc_switch"}
        installedCount={installedSkills?.length ?? 0}
        onMigrated={(location) =>
          updateSettings({ skillStorageLocation: location })
        }
      />
      <SkillSyncMethodSettings
        value={settings.skillSyncMethod ?? "auto"}
        onChange={(method) => onAutoSave({ skillSyncMethod: method })}
      />
      <CodexAuthSettings settings={settings} onChange={onAutoSave} />
      <WindowSettings settings={settings} onChange={onAutoSave} />
      <TerminalSettings
        value={settings.preferredTerminal}
        onChange={(terminal) => onAutoSave({ preferredTerminal: terminal })}
      />
      <MiniSwitcherHotkeySettings
        value={settings.miniSwitcherHotkey}
        onSaved={(miniSwitcherHotkey) => updateSettings({ miniSwitcherHotkey })}
      />
      <DesktopNotificationSettings
        value={settings.notifications}
        onChange={(notifications) => onAutoSave({ notifications })}
      />
    </m.div>
  );
}
