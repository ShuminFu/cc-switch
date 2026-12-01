import { useCallback, useEffect, useRef, useState } from "react";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { SkillsPageHandle } from "@/components/skills/SkillsPage";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import { createQueuedHandleRef } from "@/lib/queuedHandleRef";
import type { AppPanelRefs, View } from "./types";

/**
 * Refs of the lazily loaded panels: actions called while a panel's chunk
 * is still loading are queued and replayed once it mounts.
 */
export function createPanelRefs(): AppPanelRefs {
  return {
    promptPanelRef: createQueuedHandleRef<PromptPanelHandle>(["openAdd"]),
    mcpPanelRef: createQueuedHandleRef<UnifiedMcpPanelHandle>([
      "openAdd",
      "openImport",
    ]),
    skillsPageRef: createQueuedHandleRef<SkillsPageHandle>([
      "refresh",
      "openRepoManager",
    ]),
    unifiedSkillsPanelRef: createQueuedHandleRef<UnifiedSkillsPanelHandle>([
      "openDiscovery",
      "openImport",
      "openInstallFromZip",
      "openRestoreFromBackup",
      "checkUpdates",
    ]),
  };
}

const READY_TIMEOUT_MS = 5000;
const POLL_MS = 50;

const isPanelReady = (view: View, refs: AppPanelRefs): boolean => {
  switch (view) {
    case "prompts":
      return refs.promptPanelRef.current != null;
    case "mcp":
      return refs.mcpPanelRef.current != null;
    case "skills":
      return refs.unifiedSkillsPanelRef.current != null;
    case "skillsDiscovery":
      return refs.skillsPageRef.current != null;
    default:
      return true;
  }
};

/**
 * Lets the command palette (CCS-725) trigger a panel's header action: it
 * switches to the view, waits for the lazily loaded panel to mount its
 * imperative handle and then runs the action.
 */
export function usePanelActionRunner(
  refs: AppPanelRefs,
  setCurrentView: (view: View) => void,
) {
  const pendingRef = useRef<{
    view: View;
    action: (refs: AppPanelRefs) => void;
  } | null>(null);
  const [tick, setTick] = useState(0);
  const refsRef = useRef(refs);
  refsRef.current = refs;

  const runPanelAction = useCallback(
    (view: View, action: (refs: AppPanelRefs) => void) => {
      pendingRef.current = { view, action };
      setCurrentView(view);
      setTick((n) => n + 1);
    },
    [setCurrentView],
  );

  useEffect(() => {
    if (!pendingRef.current) return;
    const startedAt = Date.now();
    const attempt = () => {
      const pending = pendingRef.current;
      if (!pending) return true;
      if (isPanelReady(pending.view, refsRef.current)) {
        pendingRef.current = null;
        pending.action(refsRef.current);
        return true;
      }
      if (Date.now() - startedAt > READY_TIMEOUT_MS) {
        pendingRef.current = null;
        return true;
      }
      return false;
    };
    if (attempt()) return;
    const timer = window.setInterval(() => {
      if (attempt()) window.clearInterval(timer);
    }, POLL_MS);
    return () => window.clearInterval(timer);
  }, [tick]);

  return runPanelAction;
}
