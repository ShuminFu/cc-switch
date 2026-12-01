/**
 * AX-05: which view the app opens with (per device). `last` keeps the
 * existing behaviour (the view that was open when the app closed); `home`
 * always opens the overview.
 */
export type StartView = "last" | "home";

export const START_VIEW_STORAGE_KEY = "cc-switch-start-view";

export function readStartView(): StartView {
  try {
    return window.localStorage.getItem(START_VIEW_STORAGE_KEY) === "home"
      ? "home"
      : "last";
  } catch {
    return "last";
  }
}

export function writeStartView(value: StartView) {
  try {
    if (value === "home")
      window.localStorage.setItem(START_VIEW_STORAGE_KEY, "home");
    else window.localStorage.removeItem(START_VIEW_STORAGE_KEY);
  } catch {
    // Storage may be unavailable; the default applies next start.
  }
}
