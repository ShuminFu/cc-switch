import { promptsApi, type Prompt } from "@/lib/api/prompts";
import type { AppId } from "@/lib/api/types";
import type { VisibleApps } from "@/types";

/** Apps with a prompt file (Claude Desktop has none). */
export const PROMPT_APPS: readonly AppId[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

export type PromptCopyPlan =
  | { status: "skipped"; existingId: string }
  | { status: "create"; prompt: Prompt };

export type PromptCopyOutcome =
  | { app: AppId; status: "created"; id: string }
  | { app: AppId; status: "skipped"; existingId: string }
  | { app: AppId; status: "failed"; error: string };

/** Apps a prompt of `currentApp` can be copied to; hidden apps are left out. */
export function getPromptCopyTargets(
  currentApp: AppId,
  visibleApps?: VisibleApps,
): AppId[] {
  return PROMPT_APPS.filter(
    (app) => app !== currentApp && (visibleApps?.[app] ?? true),
  );
}

/**
 * Decides how `source` lands in a target app: nothing to do when the target
 * already holds the same (trimmed) content, otherwise a new disabled copy.
 * `nowMs` is a millisecond timestamp; prompt timestamps are stored in seconds.
 */
export function planPromptCopy(
  source: Prompt,
  targetPrompts: Record<string, Prompt>,
  nowMs: number,
): PromptCopyPlan {
  const content = source.content.trim();
  const existing = Object.values(targetPrompts).find(
    (prompt) => prompt.content.trim() === content,
  );
  if (existing) {
    return { status: "skipped", existingId: existing.id };
  }

  const baseId = `prompt-${nowMs}`;
  let id = baseId;
  for (let n = 2; id in targetPrompts; n += 1) {
    id = `${baseId}-${n}`;
  }

  const timestamp = Math.floor(nowMs / 1000);
  const prompt: Prompt = {
    id,
    name: source.name,
    content: source.content,
    enabled: false,
    createdAt: timestamp,
    updatedAt: timestamp,
  };
  if (source.description !== undefined) {
    prompt.description = source.description;
  }
  return { status: "create", prompt };
}

/**
 * Copies `source` into each target app, one after another. Copies are saved
 * disabled, so no app's live prompt file is touched. A failing target is
 * recorded and the remaining targets are still processed.
 */
export async function copyPromptToApps(
  source: Prompt,
  targets: readonly AppId[],
): Promise<PromptCopyOutcome[]> {
  const outcomes: PromptCopyOutcome[] = [];
  for (const app of targets) {
    try {
      const plan = planPromptCopy(
        source,
        await promptsApi.getPrompts(app),
        Date.now(),
      );
      if (plan.status === "skipped") {
        outcomes.push({ app, status: "skipped", existingId: plan.existingId });
        continue;
      }
      await promptsApi.upsertPrompt(app, plan.prompt.id, plan.prompt);
      outcomes.push({ app, status: "created", id: plan.prompt.id });
    } catch (error) {
      outcomes.push({
        app,
        status: "failed",
        error: error instanceof Error ? error.message : String(error),
      });
    }
  }
  return outcomes;
}

export function summarizePromptCopy(outcomes: readonly PromptCopyOutcome[]): {
  created: number;
  skipped: number;
  failed: number;
} {
  const count = (status: PromptCopyOutcome["status"]) =>
    outcomes.filter((outcome) => outcome.status === status).length;
  return {
    created: count("created"),
    skipped: count("skipped"),
    failed: count("failed"),
  };
}
