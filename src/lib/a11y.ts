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
