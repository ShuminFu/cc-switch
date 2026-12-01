export function isTextEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;

  const tagName = target.tagName;
  return (
    tagName === "INPUT" ||
    tagName === "TEXTAREA" ||
    tagName === "SELECT" ||
    target.isContentEditable
  );
}

/**
 * Callback ref that focuses the element when it mounts.
 *
 * For inputs that appear because the user just asked for them (an inline
 * rename field, a create dialog's name field): moving focus to the newly
 * revealed control is the expected behaviour. Unlike `autoFocus`, which also
 * fires on page load, this states the intent at the call site. It is a stable
 * module-level function, so React calls it only on mount and unmount.
 */
export function focusOnMount(element: HTMLElement | null): void {
  element?.focus();
}
