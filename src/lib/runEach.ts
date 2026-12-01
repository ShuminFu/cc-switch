/**
 * Run `fn` over `items` one at a time (the backend commands are single-item)
 * and collect what succeeded, what failed and the first error (UX-F4).
 */
export async function runEach<T>(
  items: T[],
  fn: (item: T) => Promise<unknown>,
): Promise<{ done: T[]; failed: T[]; error: unknown }> {
  const done: T[] = [];
  const failed: T[] = [];
  let error: unknown = null;
  for (const item of items) {
    try {
      await fn(item);
      done.push(item);
    } catch (e) {
      failed.push(item);
      error ??= e;
    }
  }
  return { done, failed, error };
}
