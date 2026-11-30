/**
 * "Review changes before applying" preferences (UX-07). Off by default and
 * remembered per action.
 */
export type ReviewAction = "switch";

const key = (action: ReviewAction) => `cc-switch-review-changes:${action}`;

export function isReviewEnabled(action: ReviewAction): boolean {
  try {
    return localStorage.getItem(key(action)) === "1";
  } catch {
    return false;
  }
}

export function setReviewEnabled(action: ReviewAction, enabled: boolean) {
  try {
    if (enabled) localStorage.setItem(key(action), "1");
    else localStorage.removeItem(key(action));
  } catch {
    // Storage unavailable: the preference just isn't remembered.
  }
}
