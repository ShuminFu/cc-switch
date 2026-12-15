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

/** The parts of a React keyboard event the Enter helpers read. */
interface EnterKeyEvent {
  key: string;
  keyCode: number;
  nativeEvent: { isComposing?: boolean };
}

/**
 * True for a keydown that belongs to IME composition (CJK input), such as the
 * Enter that commits a candidate. WebKit can deliver that Enter after
 * compositionend with keyCode 229, so isComposing alone is not enough.
 */
export function isImeEnter(event: EnterKeyEvent): boolean {
  return event.nativeEvent.isComposing === true || event.keyCode === 229;
}

/** An Enter keydown that should submit: not part of IME composition. */
export function isSubmitEnter(event: EnterKeyEvent): boolean {
  return event.key === "Enter" && !isImeEnter(event);
}
