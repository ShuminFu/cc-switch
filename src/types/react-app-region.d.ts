import "react";

declare module "react" {
  interface CSSProperties {
    /** Electron/WebKit window drag region (used by the Tauri title bar). */
    WebkitAppRegion?: "drag" | "no-drag";
  }
}
