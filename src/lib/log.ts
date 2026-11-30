/**
 * Developer diagnostics (CCS-615).
 *
 * Components may not call `console.error` (lint): a failure the user should
 * know about is shown in the UI (toast, inline error, or the global
 * mutation error policy). `logError` records the technical details of such
 * a failure — or of a harmless background one — in the webview console.
 */
export function logError(context: string, ...details: unknown[]): void {
  console.error(context, ...details);
}
