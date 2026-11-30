import { getVersion } from "@tauri-apps/api/app";
import { commands } from "@/types/generated/commands";
import i18n from "i18next";

export type UpdateChannel = "stable" | "beta";

export interface UpdateInfo {
  currentVersion: string;
  availableVersion: string;
  /** Release notes in the UI language when the manifest provides them. */
  notes?: string;
  pubDate?: string;
}

export interface CheckOptions {
  /** Kept for API compatibility; the backend applies its own timeout. */
  timeout?: number;
}

export async function getCurrentVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "";
  }
}

/**
 * Check the update channel chosen in settings (FEAT-17). The backend picks
 * the stable or beta manifest and localizes the release notes.
 */
export async function checkForUpdate(
  _opts: CheckOptions = {},
): Promise<
  { status: "up-to-date" } | { status: "available"; info: UpdateInfo }
> {
  const info = await commands.checkAppUpdate<{
    currentVersion: string;
    availableVersion: string;
    notes?: string | null;
    pubDate?: string | null;
  } | null>({ locale: i18n.language || "en" });

  if (!info) {
    return { status: "up-to-date" };
  }

  return {
    status: "available",
    info: {
      currentVersion: info.currentVersion || (await getCurrentVersion()),
      availableVersion: info.availableVersion,
      notes: info.notes ?? undefined,
      pubDate: info.pubDate ?? undefined,
    },
  };
}
