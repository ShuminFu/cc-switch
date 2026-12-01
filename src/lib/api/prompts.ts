import { invoke } from "@/lib/tauri";
import { commands } from "@/types/generated/commands";
import type { PromptVersion } from "@/types/generated/PromptVersion";
import type { AppId } from "./types";

export type { PromptVersion };

export interface Prompt {
  id: string;
  name: string;
  content: string;
  description?: string;
  enabled: boolean;
  createdAt?: number;
  updatedAt?: number;
}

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
    return await invoke("restore_prompt_version", {
      app,
      promptId,
      versionId,
    });
  },

  async getCurrentFileContent(app: AppId): Promise<string | null> {
    return await commands.getCurrentPromptFileContent({ app });
  },
};
