import { getVersion } from "@tauri-apps/api/app";
import { settingsApi } from "@/lib/api/settings";

export type UpdateChannel = "stable" | "beta";

export interface UpdateInfo {
  currentVersion: string;
  availableVersion: string;
  notes?: string;
  pubDate?: string;
}

export interface CheckOptions {
  timeout?: number;
  channel?: UpdateChannel;
}

export async function getCurrentVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "";
  }
}

export async function checkForUpdate(
  opts: CheckOptions = {},
): Promise<
  { status: "up-to-date" } | { status: "available"; info: UpdateInfo }
> {
  // 后端按设置中的更新通道选择清单地址（FEAT-14）
  const currentVersion = await getCurrentVersion();
  const timeout = opts.timeout ?? 30000;
  const update = await Promise.race([
    settingsApi.checkForUpdate(),
    new Promise<never>((_, reject) =>
      setTimeout(() => reject(new Error("update check timed out")), timeout),
    ),
  ]);

  if (!update) {
    return { status: "up-to-date" };
  }

  return {
    status: "available",
    info: {
      currentVersion,
      availableVersion: update.version,
      notes: update.notes ?? undefined,
      pubDate: update.date ?? undefined,
    },
  };
}
