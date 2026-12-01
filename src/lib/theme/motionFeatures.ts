/**
 * The framer-motion feature bundle for `m.*` components (CCS-1102). It is
 * imported lazily by ThemeProvider's LazyMotion, so the animation engine
 * (visual element, animation state, gestures) is fetched after the first
 * render instead of with the startup chunk; until it arrives, `m.*`
 * components render their initial style.
 */
import { domAnimation } from "framer-motion";

export default domAnimation;
