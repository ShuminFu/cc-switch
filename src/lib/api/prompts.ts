import { commands as promptCommands } from "./bindings/prompt";
import { unwrap, unwrapAs } from "@/lib/api/invoke";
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
    return await unwrapAs(promptCommands.getPrompts(app));
  },

  async upsertPrompt(app: AppId, id: string, prompt: Prompt): Promise<void> {
    return await unwrap(promptCommands.upsertPrompt(app, id, prompt));
  },

  async deletePrompt(app: AppId, id: string): Promise<void> {
    return await unwrap(promptCommands.deletePrompt(app, id));
  },

  async enablePrompt(app: AppId, id: string): Promise<void> {
    return await unwrap(promptCommands.enablePrompt(app, id));
  },

  async importFromFile(app: AppId): Promise<string> {
    return await unwrap(promptCommands.importPromptFromFile(app));
  },

  async getCurrentFileContent(app: AppId): Promise<string | null> {
    return await unwrap(promptCommands.getCurrentPromptFileContent(app));
  },
};
