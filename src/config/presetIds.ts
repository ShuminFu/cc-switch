/**
 * Stable preset identifiers (FE-02).
 *
 * Preset ids used to be array indexes (`codex-3`), so reordering or inserting
 * a preset silently changed which preset an id pointed to. Ids are now derived
 * from the preset name (`codex-deepseek`), de-duplicated with a numeric
 * suffix, and lookups also accept the legacy index form.
 */

/** Lower-case ASCII slug of a preset name. */
export function presetSlug(name: string): string {
  const slug = name
    .normalize("NFKD")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return slug || "preset";
}

/** Stable ids for a preset list, in list order. */
export function buildPresetIds(
  app: string,
  presets: ReadonlyArray<{ name: string }>,
): string[] {
  const seen = new Map<string, number>();
  return presets.map((preset) => {
    const base = `${app}-${presetSlug(preset.name)}`;
    const count = (seen.get(base) ?? 0) + 1;
    seen.set(base, count);
    return count === 1 ? base : `${base}-${count}`;
  });
}

/**
 * Find a preset by stable id. Legacy index ids (`${app}-<n>`) are still
 * accepted so ids stored before this change keep resolving.
 */
export function findPresetById<T extends { name: string }>(
  app: string,
  presets: ReadonlyArray<T>,
  id: string | null | undefined,
): T | undefined {
  if (!id) return undefined;
  const ids = buildPresetIds(app, presets);
  const index = ids.indexOf(id);
  if (index >= 0) return presets[index];
  const legacy = id.match(new RegExp(`^${app.replace(/[-]/g, "\\-")}-(\\d+)$`));
  if (legacy) return presets[Number(legacy[1])];
  return undefined;
}
