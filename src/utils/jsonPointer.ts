/**
 * Minimal RFC 6901 JSON Pointer setter (FEAT-07: the bundle importer reports
 * stripped secret fields as pointers such as `/env/ANTHROPIC_AUTH_TOKEN`).
 *
 * Returns a deep-copied object with the value set; only existing containers
 * are walked (the pointer came from this object's own shape).
 */
export function setJsonPointer<T>(
  target: T,
  pointer: string,
  value: unknown,
): T {
  if (pointer === "") return value as T;
  if (!pointer.startsWith("/")) {
    throw new Error(`Invalid JSON pointer: ${pointer}`);
  }
  const tokens = pointer
    .slice(1)
    .split("/")
    .map((t) => t.replace(/~1/g, "/").replace(/~0/g, "~"));
  const root = structuredClone(target) as unknown;
  let node = root as Record<string, unknown> | unknown[];
  for (let i = 0; i < tokens.length - 1; i++) {
    const next = (node as Record<string, unknown>)[tokens[i]];
    if (next === null || typeof next !== "object") {
      throw new Error(`JSON pointer ${pointer} does not resolve`);
    }
    node = next as Record<string, unknown> | unknown[];
  }
  (node as Record<string, unknown>)[tokens[tokens.length - 1]] = value;
  return root as T;
}

/** Last pointer segment, unescaped — a readable field label. */
export function jsonPointerLabel(pointer: string): string {
  const last = pointer.split("/").pop() ?? pointer;
  return last.replace(/~1/g, "/").replace(/~0/g, "~");
}
