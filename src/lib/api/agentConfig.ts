import { commands } from "@/types/generated/commands";
import type { CodexProfileEntry } from "@/types/generated/CodexProfileEntry";
import type { HookRunResult } from "@/types/generated/HookRunResult";
import type { HooksOverview } from "@/types/generated/HooksOverview";
import type { LiveHook } from "@/types/generated/LiveHook";
import type { ManagedHook } from "@/types/generated/ManagedHook";
import type { PresetStatus } from "@/types/generated/PresetStatus";
import type { LiveChangePreview } from "@/types/generated/LiveChangePreview";
import type { ClaudeStatusLineInfo } from "@/types/generated/ClaudeStatusLineInfo";

export type {
  ClaudeStatusLineInfo,
  CodexProfileEntry,
  HookRunResult,
  HooksOverview,
  LiveHook,
  ManagedHook,
  PresetStatus,
};

/** Apps whose permissions / sandbox can be preset (AG-08). */
export type PresetApp = "claude" | "codex";

/** Claude Code hooks (AG-05), permission presets (AG-08), Codex profiles (AG-04). */
export const agentConfigApi = {
  hooks: (): Promise<HooksOverview> => commands.getClaudeHooks(),
  upsertHook: (hook: ManagedHook): Promise<ManagedHook> =>
    commands.upsertClaudeHook({ hook }),
  setHookEnabled: (id: string, enabled: boolean): Promise<void> =>
    commands.setClaudeHookEnabled({ id, enabled }),
  deleteHook: (id: string): Promise<void> => commands.deleteClaudeHook({ id }),
  adoptHook: (hook: LiveHook): Promise<ManagedHook> =>
    commands.adoptClaudeHook({ hook }),
  testHook: (hook: {
    event: string;
    matcher?: string | null;
    command: string;
    timeout?: number | null;
  }): Promise<HookRunResult> => commands.testClaudeHook({ ...hook }),

  presets: (): Promise<PresetStatus> => commands.getPermissionPresets(),
  previewPreset: (
    app: PresetApp,
    presetId: string | null,
    projectDir?: string | null,
  ): Promise<LiveChangePreview> =>
    commands.previewPermissionPreset({ app, presetId, projectDir }),
  setPreset: (
    app: PresetApp,
    presetId: string | null,
    projectDir?: string | null,
  ): Promise<void> =>
    commands.setPermissionPreset({ app, presetId, projectDir }),

  codexProfiles: (): Promise<CodexProfileEntry[]> =>
    commands.listCodexProfiles(),
  setCodexProfileExposed: (providerId: string, exposed: boolean) =>
    commands.setCodexProfileExposed({ providerId, exposed }),

  /** OB-03: the CC Switch status line in Claude Code. */
  statusLine: (): Promise<ClaudeStatusLineInfo> =>
    commands.getClaudeStatusLine(),
  setStatusLine: (enabled: boolean): Promise<ClaudeStatusLineInfo> =>
    commands.setClaudeStatusLine({ enabled }),
};
