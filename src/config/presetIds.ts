/**
 * Stable preset identifiers (FE-02).
 *
 * Preset ids used to be array indexes (`codex-3`), so reordering or inserting
 * a preset silently changed which preset an id pointed to. Bundled presets now
 * carry an explicit id (`deepseek.codex`, see `presets/resolve.ts`); presets
 * without one (e.g. from the remote catalog) get a name-derived id
 * (`codex-deepseek`), de-duplicated with a numeric suffix. Lookups also accept
 * the older name-derived and index forms so previously stored ids still
 * resolve.
 */

interface PresetLike {
  name: string;
  id?: string;
}

/** Lower-case ASCII slug of a preset name. */
export function presetSlug(name: string): string {
  const slug = name
    .normalize("NFKD")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return slug || "preset";
}

/** Name-derived ids (`${app}-<slug>`), in list order. */
function buildNameIds(app: string, presets: ReadonlyArray<PresetLike>) {
  const seen = new Map<string, number>();
  return presets.map((preset) => {
    const base = `${app}-${presetSlug(preset.name)}`;
    const count = (seen.get(base) ?? 0) + 1;
    seen.set(base, count);
    return count === 1 ? base : `${base}-${count}`;
  });
}

/** Stable ids for a preset list, in list order (explicit `id` wins). */
export function buildPresetIds(
  app: string,
  presets: ReadonlyArray<PresetLike>,
): string[] {
  const nameIds = buildNameIds(app, presets);
  return presets.map((preset, index) => preset.id || nameIds[index]);
}

/**
 * Find a preset by stable id. Name-derived ids (`${app}-<slug>`) and legacy
 * index ids (`${app}-<n>`) are still accepted so ids stored before this change
 * keep resolving.
 */
export function findPresetById<T extends PresetLike>(
  app: string,
  presets: ReadonlyArray<T>,
  id: string | null | undefined,
): T | undefined {
  if (!id) return undefined;
  const byId = buildPresetIds(app, presets).indexOf(id);
  if (byId >= 0) return presets[byId];
  const byName = buildNameIds(app, presets).indexOf(id);
  if (byName >= 0) return presets[byName];
  const legacy = id.match(new RegExp(`^${app.replace(/[-]/g, "\\-")}-(\\d+)$`));
  if (legacy) return presets[Number(legacy[1])];
  return undefined;
}
