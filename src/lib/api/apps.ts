import { invoke } from "@/lib/tauri";

export interface AppCapabilities {
  additive: boolean;
  mcp: boolean;
  skills: boolean;
  proxyTakeover: boolean;
  deeplinkProvider: boolean;
  sessions: boolean;
}

export interface AppInfo {
  id: string;
  aliases: string[];
  capabilities: AppCapabilities;
}

/** Supported apps and what each supports, from the backend app registry. */
export const appsApi = {
  async getAppCapabilities(): Promise<AppInfo[]> {
    return invoke("get_app_capabilities");
  },
};
