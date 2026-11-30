import { getVersion } from "@tauri-apps/api/app";
import { typedInvoke } from "@/lib/api/commands";

/** Update channel (CCS-801). Stored as `settings.updateChannel`. */
export type UpdateChannel = "stable" | "beta";

export const UPDATE_CHANNELS: readonly UpdateChannel[] = ["stable", "beta"];

/** Unknown or missing values mean stable, matching the backend. */
export function normalizeUpdateChannel(raw: unknown): UpdateChannel {
  return typeof raw === "string" && raw.trim().toLowerCase() === "beta"
    ? "beta"
    : "stable";
}

/** Payload of the `check_app_update` command. */
export interface AppUpdateInfo {
  currentVersion: string;
  version: string;
  notes?: string | null;
  date?: string | null;
  channel: UpdateChannel;
}

export interface UpdateInfo {
  currentVersion: string;
  availableVersion: string;
  notes?: string;
  pubDate?: string;
  channel: UpdateChannel;
}

export interface CheckOptions {
  timeout?: number;
  // No `channel` option (CCS-530): the channel is a setting
  // (`settings.updateChannel`) read by the backend, so the check, the
  // download and the recovery screen all use the same one (CCS-801).
}

export async function getCurrentVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "";
  }
}

/**
 * Check for an update on the configured channel.
 *
 * The JS updater plugin can only use the endpoints from tauri.conf.json, so
 * the check runs in the backend (`check_app_update`), which picks the
 * manifest for the channel stored in the settings. The download in
 * `install_update_and_restart` uses the same channel.
 */
export async function checkForUpdate(
  opts: CheckOptions = {},
): Promise<
  { status: "up-to-date" } | { status: "available"; info: UpdateInfo }
> {
  const update = await typedInvoke("check_app_update", {
    timeoutMs: opts.timeout ?? 30000,
  });

  if (!update) {
    return { status: "up-to-date" };
  }

  const info: UpdateInfo = {
    currentVersion: update.currentVersion || (await getCurrentVersion()),
    availableVersion: update.version ?? "",
    notes: update.notes ?? undefined,
    pubDate: update.date ?? undefined,
    channel: normalizeUpdateChannel(update.channel),
  };

  return { status: "available", info };
}
