import { invoke, call } from "./invoke";
import { commands } from "@/lib/bindings";
import type { AppId } from "./types";
import type {
  PiPromptFileKind,
  PiPromptFileSnapshot,
  PiPromptTemplate,
} from "@/lib/bindings";

export interface Prompt {
  id: string;
  name: string;
  content: string;
  description?: string;
  enabled: boolean;
  createdAt?: number;
  updatedAt?: number;
}

// Pi prompt file shapes come from the Rust structs (src/lib/bindings.ts).
export type {
  PiPromptFileKind,
  PiPromptFileSnapshot,
  PiPromptTemplate,
} from "@/lib/bindings";

export const promptsApi = {
  async getPrompts(app: AppId): Promise<Record<string, Prompt>> {
    return await invoke("get_prompts", { app });
  },

  async upsertPrompt(app: AppId, id: string, prompt: Prompt): Promise<void> {
    return await invoke("upsert_prompt", { app, id, prompt });
  },

  async deletePrompt(app: AppId, id: string): Promise<void> {
    return await call(commands.deletePrompt(app, id));
  },

  async enablePrompt(app: AppId, id: string): Promise<void> {
    return await call(commands.enablePrompt(app, id));
  },

  async importFromFile(app: AppId): Promise<string> {
    return await call(commands.importPromptFromFile(app));
  },

  async getCurrentFileContent(app: AppId): Promise<string | null> {
    return await call(commands.getCurrentPromptFileContent(app));
  },

  async getPiPromptFile(kind: PiPromptFileKind): Promise<PiPromptFileSnapshot> {
    return await call(commands.getPiPromptFile(kind));
  },

  async replacePiPromptFile(
    kind: PiPromptFileKind,
    expectedRevision: string,
    content: string,
  ): Promise<PiPromptFileSnapshot> {
    return await call(
      commands.replacePiPromptFile(kind, expectedRevision, content),
    );
  },

  async deletePiPromptFile(
    kind: PiPromptFileKind,
    expectedRevision: string,
  ): Promise<boolean> {
    return await call(commands.deletePiPromptFile(kind, expectedRevision));
  },

  async listPiPromptTemplates(): Promise<PiPromptTemplate[]> {
    return await call(commands.listPiPromptTemplates());
  },

  async upsertPiPromptTemplate(
    slug: string,
    expectedRevision: string,
    content: string,
    originalSlug?: string,
  ): Promise<PiPromptTemplate> {
    return await call(
      commands.upsertPiPromptTemplate(
        slug,
        originalSlug ?? null,
        expectedRevision,
        content,
      ),
    );
  },

  async deletePiPromptTemplate(
    slug: string,
    expectedRevision: string,
  ): Promise<boolean> {
    return await call(commands.deletePiPromptTemplate(slug, expectedRevision));
  },
};
