import type { CSSProperties } from "react";

/** Tauri/WebKit window drag regions (`-webkit-app-region`), typed (FE-12). */
type AppRegionStyle = CSSProperties & {
  WebkitAppRegion?: "drag" | "no-drag";
};

/** Style for an element that drags the window. */
export const dragStyle = (extra: CSSProperties = {}): CSSProperties =>
  ({ WebkitAppRegion: "drag", ...extra }) as AppRegionStyle;

/** Style for an interactive element inside a drag region. */
export const NO_DRAG_STYLE: CSSProperties = {
  WebkitAppRegion: "no-drag",
} as AppRegionStyle;
