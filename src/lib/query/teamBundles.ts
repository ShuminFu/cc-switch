/** Query options of the team-bundle section (CCS-723, CCS-1209). */
import { queryOptions } from "@tanstack/react-query";
import { mcpApi } from "@/lib/api/mcp";
import { promptsApi } from "@/lib/api/prompts";
import { teamBundlesApi } from "@/lib/api/teamBundles";
import type { AppId } from "@/lib/api";
import { queryKeys } from "./keys";

export const signingKeyOptions = () =>
  queryOptions({
    queryKey: queryKeys.teamBundles.signingKey,
    queryFn: () => teamBundlesApi.getSigningKey(),
  });

export const trustedKeysOptions = () =>
  queryOptions({
    queryKey: queryKeys.teamBundles.trustedKeys,
    queryFn: () => teamBundlesApi.listTrustedKeys(),
  });

export const bundlePromptsOptions = (app: AppId) =>
  queryOptions({
    queryKey: queryKeys.teamBundles.prompts(app),
    queryFn: () => promptsApi.getPrompts(app),
  });

export const allMcpServersOptions = () =>
  queryOptions({
    queryKey: queryKeys.mcp.all,
    queryFn: () => mcpApi.getAllServers(),
  });
