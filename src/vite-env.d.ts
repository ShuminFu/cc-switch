/// <reference types="vite/client" />

import "react";

declare module "react" {
  interface CSSProperties {
    /** Tauri / Electron 窗口拖动区域（WebKit 私有属性） */
    WebkitAppRegion?: "drag" | "no-drag";
  }
}

export {};
