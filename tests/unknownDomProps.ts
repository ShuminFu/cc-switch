// Detects React's "does not recognize the `x` prop on a DOM element" warning
// in console.error arguments (CCS-028). React 18 passes a format string plus
// the prop name; some paths pass the already formatted message.
const FORMAT = /React does not recognize the `%s` prop on a DOM element/;
const FORMATTED =
  /React does not recognize the `([^`]+)` prop on a DOM element/;

export function unknownDomPropName(args: readonly unknown[]): string | null {
  const [first, second] = args;
  if (typeof first !== "string") return null;
  if (FORMAT.test(first)) return String(second);
  return first.match(FORMATTED)?.[1] ?? null;
}
