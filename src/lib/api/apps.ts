import { commands } from "@/types/generated/commands";

import type { AppCapabilities } from "@/types/generated/AppCapabilities";
import type { AppInfo } from "@/types/generated/AppInfo";

export type { AppCapabilities, AppInfo };

/** Supported apps and what each supports, from the backend app registry. */
export const appsApi = {
  async getAppCapabilities(): Promise<AppInfo[]> {
    return commands.getAppCapabilities();
  },
};
