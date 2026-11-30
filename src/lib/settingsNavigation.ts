/**
 * UX-16: deep links to individual settings. Any view calls
 * `requestSettingsFocus(id)`; App opens the settings view on the entry's
 * tab and the settings page opens the accordion section and scrolls to the
 * setting (also when the page mounts after the request).
 */
import { findSetting, type SettingEntry } from "@/lib/settingsRegistry";

export const SETTINGS_FOCUS_EVENT = "cc-switch:focus-setting";

export interface SettingsFocusDetail {
  id: string;
}

let pending: string | undefined;

export function requestSettingsFocus(id: string) {
  if (!findSetting(id)) {
    console.warn(`[settings] unknown setting id: ${id}`);
    return;
  }
  pending = id;
  window.dispatchEvent(
    new CustomEvent<SettingsFocusDetail>(SETTINGS_FOCUS_EVENT, {
      detail: { id },
    }),
  );
}

/** Consume a focus request made before the settings page mounted. */
export function takePendingSettingsFocus(): string | undefined {
  const value = pending;
  pending = undefined;
  return value;
}

const nextFrame = () =>
  new Promise<void>((resolve) => {
    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => resolve());
    } else {
      setTimeout(resolve, 0);
    }
  });

const HIGHLIGHT_CLASS = "setting-highlight";

/**
 * Open the entry's accordion section (when closed) and scroll to it,
 * briefly highlighting the target. The tab must already be active.
 * Resolves to the element that was focused, if any.
 */
export async function revealSetting(
  entry: SettingEntry,
  root: ParentNode = document,
): Promise<HTMLElement | null> {
  await nextFrame();
  let sectionEl: HTMLElement | null = null;
  if (entry.section) {
    sectionEl = root.querySelector<HTMLElement>(
      `[data-settings-section="${entry.section}"]`,
    );
    const trigger = sectionEl?.querySelector<HTMLElement>(
      'button[data-state="closed"]',
    );
    if (sectionEl?.getAttribute("data-state") === "closed" && trigger) {
      trigger.click();
      await nextFrame();
    }
  }
  const anchor = entry.anchor ?? entry.id;
  const target =
    root.querySelector<HTMLElement>(`[data-setting-id="${anchor}"]`) ??
    sectionEl;
  if (!target) return null;
  target.scrollIntoView?.({ behavior: "smooth", block: "center" });
  target.classList.add(HIGHLIGHT_CLASS);
  window.setTimeout(() => target.classList.remove(HIGHLIGHT_CLASS), 2000);
  return target;
}
