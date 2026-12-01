import { commands } from "@/types/generated/commands";
import type { PromptVersion } from "@/types/generated/PromptVersion";
import type { PromptSettings } from "@/types/generated/PromptSettings";
import type { AppId } from "./types";
import type { Prompt } from "@/types/generated/Prompt";
export type { Prompt };

export type { PromptVersion, PromptSettings };

export const promptsApi = {
  async getPrompts(app: AppId): Promise<Record<string, Prompt>> {
    return await commands.getPrompts({ app });
  },

  async upsertPrompt(app: AppId, id: string, prompt: Prompt): Promise<void> {
    return await commands.upsertPrompt({ app, id, prompt });
  },

  async deletePrompt(app: AppId, id: string): Promise<void> {
    return await commands.deletePrompt({ app, id });
  },

  async enablePrompt(app: AppId, id: string): Promise<void> {
    return await commands.enablePrompt({ app, id });
  },

  async importFromFile(app: AppId): Promise<string> {
    return await commands.importPromptFromFile({ app });
  },

  /** PL-14: saved versions, newest first. */
  listVersions(app: AppId, promptId: string): Promise<PromptVersion[]> {
    return commands.listPromptVersions(app, promptId);
  },

  /** PL-14: restore a version; an active prompt's live file is rewritten. */
  async restoreVersion(
    app: AppId,
    promptId: string,
    versionId: number,
  ): Promise<Prompt> {
    return await commands.restorePromptVersion({
      app,
      promptId,
      versionId,
    });
  },

  async getCurrentFileContent(app: AppId): Promise<string | null> {
    return await commands.getCurrentPromptFileContent({ app });
  },

  /** AG-13: enable / disable one prompt without touching the others. */
  setEnabled(app: AppId, id: string, enabled: boolean): Promise<void> {
    return commands.setPromptEnabled({ app, id, enabled });
  },

  /** AG-13: order of the composed prompts. */
  reorder(app: AppId, ids: string[]): Promise<void> {
    return commands.reorderPrompts({ app, ids });
  },

  /** AG-13: composition mode on / off. */
  setCompose(app: AppId, enabled: boolean): Promise<void> {
    return commands.setPromptCompose({ app, enabled });
  },

  getSettings(app: AppId): Promise<PromptSettings> {
    return commands.getPromptSettings({ app });
  },

  /** CA-13: global prompt variables. */
  setVariables(variables: Record<string, string>): Promise<void> {
    return commands.setPromptVariables({ variables });
  },
};
