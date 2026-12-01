import type { ReactNode } from "react";
import { MotionConfig } from "framer-motion";

/**
 * A11Y-05: framer-motion follows the OS "reduce motion" setting — transforms
 * and layout animations are skipped, opacity fades stay. CSS animations are
 * handled by the `prefers-reduced-motion` block in index.css.
 */
export function AppMotionConfig({ children }: { children: ReactNode }) {
  return <MotionConfig reducedMotion="user">{children}</MotionConfig>;
}
