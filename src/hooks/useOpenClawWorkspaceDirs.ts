import { useEffect, useState } from "react";
import { workspaceApi, type OpenClawWorkspaceDirs } from "@/lib/api/workspace";

/**
 * The OpenClaw workspace and daily-memory directories, resolved by the backend
 * from `agents.defaults.workspace` (CCS-232). `null` until they are known.
 * Fetched again each time `enabled` turns true.
 */
export function useOpenClawWorkspaceDirs(
  enabled = true,
): OpenClawWorkspaceDirs | null {
  const [dirs, setDirs] = useState<OpenClawWorkspaceDirs | null>(null);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    workspaceApi.getDirectories().then(
      (resolved) => {
        if (!cancelled) setDirs(resolved);
      },
      (error) => {
        console.error("Failed to resolve the OpenClaw workspace:", error);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [enabled]);

  return dirs;
}
