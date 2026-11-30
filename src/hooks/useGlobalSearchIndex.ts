import { useQuery } from "@tanstack/react-query";
import {
  mcpApi,
  promptsApi,
  providersApi,
  skillsApi,
  uxApi,
  type AppId,
} from "@/lib/api";
import { APP_IDS } from "@/config/appIds";
import { buildSearchIndex, type SearchItem } from "@/lib/globalSearch";

const PROMPT_APPS: AppId[] = ["claude", "codex", "gemini"];

async function settle<T>(promise: Promise<T>, fallback: T): Promise<T> {
  try {
    return (await promise) ?? fallback;
  } catch {
    return fallback;
  }
}

/** Collect every searchable item from the backend. */
export async function loadSearchItems(): Promise<SearchItem[]> {
  const [providerMaps, mcpServers, skills, promptMaps, resourceTags] =
    await Promise.all([
      Promise.all(
        APP_IDS.map(async (app) => ({
          app,
          providers: await settle(providersApi.getAll(app), {}),
        })),
      ),
      settle(mcpApi.getAllServers(), {}),
      settle(skillsApi.getInstalled(), []),
      Promise.all(
        PROMPT_APPS.map(async (app) => ({
          app,
          prompts: await settle(promptsApi.getPrompts(app), {}),
        })),
      ),
      settle(uxApi.getResourceTags(), {}),
    ]);

  const items: SearchItem[] = [];
  for (const { app, providers } of providerMaps) {
    for (const provider of Object.values(providers)) {
      items.push({
        kind: "provider",
        id: provider.id,
        app,
        title: provider.name,
        subtitle: provider.notes ?? provider.websiteUrl,
        tags: provider.meta?.tags ?? [],
      });
    }
  }
  for (const server of Object.values(mcpServers)) {
    items.push({
      kind: "mcp",
      id: server.id,
      title: server.name || server.id,
      subtitle: server.description,
      tags: server.tags ?? [],
    });
  }
  for (const skill of skills) {
    items.push({
      kind: "skill",
      id: skill.id,
      title: skill.name,
      subtitle: skill.description,
      tags: resourceTags.skill?.[skill.id] ?? [],
    });
  }
  for (const { app, prompts } of promptMaps) {
    for (const prompt of Object.values(prompts)) {
      items.push({
        kind: "prompt",
        id: prompt.id,
        app,
        title: prompt.name,
        subtitle: prompt.description,
        tags: resourceTags.prompt?.[`${app}/${prompt.id}`] ?? [],
      });
    }
  }
  return items;
}

/** Search index over providers, MCP, skills and prompts (UX-06). */
export function useGlobalSearchIndex(enabled: boolean) {
  return useQuery({
    queryKey: ["globalSearch"],
    queryFn: async () => buildSearchIndex(await loadSearchItems()),
    enabled,
    staleTime: 30_000,
  });
}
