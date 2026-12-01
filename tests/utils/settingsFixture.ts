import type { Settings } from "@/types";

/**
 * Settings as the backend sends them (REF-02: `Settings` is the generated
 * `AppSettings`, whose always-sent switches are required), with the Rust
 * defaults for every field the test does not set.
 */
export function settingsFixture(overrides: Partial<Settings> = {}): Settings {
  return {
    showInTray: true,
    minimizeToTrayOnClose: true,
    useAppWindowControls: false,
    enableClaudePluginIntegration: false,
    skipClaudeOnboarding: false,
    launchOnStartup: false,
    silentStartup: false,
    enableLocalProxy: false,
    enableFailoverToggle: false,
    showProfileSwitcher: true,
    preserveCodexOfficialAuthOnSwitch: false,
    unifyCodexSessionHistory: false,
    skillSyncMethod: "auto",
    skillStorageLocation: "cc_switch",
    ...overrides,
  };
}
