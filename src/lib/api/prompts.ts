import {
  commands as promptCommands,
  type Prompt as GeneratedPrompt,
  type PromptExportResult,
} from "./bindings/prompt";
import { denseRecord, unwrap } from "@/lib/api/invoke";
import type { AppId } from "./types";

/** 由 Rust 生成（REF-02） */
export type Prompt = GeneratedPrompt;

export const promptsApi = {
  async getPrompts(app: AppId): Promise<Record<string, Prompt>> {
    return denseRecord(await unwrap(promptCommands.getPrompts(app)));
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

  /** 模板展开预览（PROMPT-F1） */
  async renderPreview(app: AppId, content: string): Promise<string> {
    return await unwrap(promptCommands.renderPromptPreview(app, content));
  },

  /** 写入项目目录下的 CLAUDE.md / AGENTS.md / GEMINI.md（PROMPT-F1） */
  async exportToProject(
    app: AppId,
    id: string,
    dir: string,
    overwrite: boolean,
  ): Promise<PromptExportResult> {
    return await unwrap(
      promptCommands.exportPromptToProject(app, id, dir, overwrite),
    );
  },
};
