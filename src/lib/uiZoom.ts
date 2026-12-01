import { getCurrentWebview } from "@tauri-apps/api/webview";

/**
 * AX-02: apply the interface scale. In the app this is the WebView's own
 * zoom (like browser zoom: the layout reflows to the smaller viewport);
 * outside Tauri (dev in a browser, tests) CSS `zoom` on the root element.
 */
export async function applyUiZoom(scale: number): Promise<void> {
  const root = document.documentElement;
  // Current scale for styles and the desktop E2E check.
  root.dataset.uiZoom = String(scale);
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    try {
      await getCurrentWebview().setZoom(scale);
      return;
    } catch (error) {
      console.warn("[ui-zoom] WebView zoom failed, using CSS zoom", error);
    }
  }
  if (scale === 1) root.style.removeProperty("zoom");
  else root.style.setProperty("zoom", String(scale));
}
