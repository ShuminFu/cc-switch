/**
 * Prompt files.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { Prompt } from "../prompts";
import type { AppId } from "../types";

export interface PromptsCommands {
  delete_prompt: {
    args: { app: AppId; id: string };
    result: void;
  };
  enable_prompt: {
    args: { app: AppId; id: string };
    result: void;
  };
  get_current_prompt_file_content: {
    args: { app: AppId };
    result: string | null;
  };
  get_prompts: {
    args: { app: AppId };
    result: Record<string, Prompt>;
  };
  import_prompt_from_file: {
    args: { app: AppId };
    result: string;
  };
  upsert_prompt: {
    args: { app: AppId; id: string; prompt: Prompt };
    result: void;
  };
}
