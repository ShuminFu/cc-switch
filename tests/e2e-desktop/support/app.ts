// CA-11: helpers shared by the desktop specs.
import { $, browser } from "@wdio/globals";

/** Open `view` the way a restart would (the last view is restored from storage). */
export async function openView(view: string): Promise<void> {
  await $("main").waitForDisplayed({ timeout: 60_000 });
  await browser.execute(
    (v: string) => localStorage.setItem("cc-switch-last-view", v),
    view,
  );
  await browser.refresh();
  await $("main").waitForDisplayed({ timeout: 60_000 });
}

/**
 * Call a backend command through the page's real IPC bridge. Used where the
 * UI would open a native GTK file dialog, which WebDriver cannot drive (and
 * Tauri's `__TAURI_INTERNALS__` is frozen, so the dialog commands cannot be
 * stubbed in the page).
 */
export async function ipc<T>(
  cmd: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  return (await browser.execute(
    (c: string, a: Record<string, unknown>) =>
      (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (cmd: string, args: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__.invoke(c, a),
    cmd,
    args,
  )) as T;
}

/** Wait until `check` returns true (file system side effects of the app). */
export async function waitForFile(
  check: () => boolean,
  timeoutMsg: string,
  timeout = 15_000,
): Promise<void> {
  await browser.waitUntil(
    () => {
      try {
        return check();
      } catch {
        return false; // not written yet
      }
    },
    { timeout, timeoutMsg },
  );
}
