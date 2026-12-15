import type { InstalledSkill } from "@/lib/api/skills";

/**
 * 合并本次导入结果到已安装缓存，按 id 去重。
 *
 * 同一技能重复出现时以新记录为准，避免 mutation 被重复触发时
 * 在 installed 列表中看到重复条目。imported 为空时返回原引用，
 * 让 React Query 跳过无谓的订阅者通知。
 */
export function mergeImportedSkills(
  existing: InstalledSkill[] | undefined,
  imported: InstalledSkill[],
): InstalledSkill[] {
  if (imported.length === 0) return existing ?? imported;

  const merged = new Map(existing?.map((skill) => [skill.id, skill]));
  for (const skill of imported) {
    merged.set(skill.id, skill);
  }
  return Array.from(merged.values());
}

/**
 * Insert or replace one installed skill by id (FE-ARCH-44). An existing
 * entry keeps its position so the list does not jump on reinstall.
 */
export function upsertInstalledSkill(
  existing: InstalledSkill[] | undefined,
  skill: InstalledSkill,
): InstalledSkill[] {
  if (!existing) return [skill];
  const index = existing.findIndex((s) => s.id === skill.id);
  if (index === -1) return [...existing, skill];
  const next = [...existing];
  next[index] = skill;
  return next;
}
