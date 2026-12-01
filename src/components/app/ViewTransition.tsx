import type { ReactNode } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { useDisplayPrefs } from "@/components/DisplayPrefsProvider";

/**
 * Cross-fade between views. AX-01: with reduced motion the new view is
 * shown at once (no animated wrapper at all).
 */
export function ViewTransition({
  viewKey,
  children,
}: {
  viewKey: string;
  children: ReactNode;
}) {
  const { reducedMotion } = useDisplayPrefs();
  if (reducedMotion) {
    return (
      <div key={viewKey} className="flex-1 min-h-0" data-view-transition="none">
        {children}
      </div>
    );
  }
  return (
    <AnimatePresence mode="wait">
      <motion.div
        key={viewKey}
        className="flex-1 min-h-0"
        data-view-transition="fade"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ duration: 0.2 }}
      >
        {children}
      </motion.div>
    </AnimatePresence>
  );
}
