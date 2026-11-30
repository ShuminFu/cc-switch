import { useCallback, useEffect, useRef, useState } from "react";
import type { AppPanelRefs, View } from "./types";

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
