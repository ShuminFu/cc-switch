import type React from "react";

/**
 * Keyboard handler that activates `fn` on Enter / Space, for elements that
 * act as buttons but are not `<button>` (FE-08). Pair with `role="button"`
 * and `tabIndex={0}`.
 */
export const activateOnKey =
  (fn: () => void) =>
  (e: React.KeyboardEvent): void => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      fn();
    }
  };

/** Props that make a non-button element keyboard-operable like a button. */
export const buttonLikeProps = (fn: () => void) => ({
  role: "button" as const,
  tabIndex: 0,
  onClick: fn,
  onKeyDown: activateOnKey(fn),
});

/**
 * Ref callback that focuses an element when it mounts, for inputs that appear
 * in response to a user action (inline rename, opened search box). Use it
 * instead of `autoFocus` (jsx-a11y/no-autofocus, UX-03); it is a stable
 * module-level function, so React calls it on mount only.
 */
export const focusOnMount = (el: HTMLElement | null): void => {
  el?.focus();
};
