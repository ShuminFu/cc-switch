import { commands } from "@/types/generated/commands";
import type { AppId } from "./types";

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

  async getCurrentFileContent(app: AppId): Promise<string | null> {
    return await commands.getCurrentPromptFileContent({ app });
  },
};
