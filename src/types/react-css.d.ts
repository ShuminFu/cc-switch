import "react";

declare module "react" {
  interface CSSProperties {
    /** WebKit window drag region (used by the Tauri title bar). */
    WebkitAppRegion?: "drag" | "no-drag";
  }
}
