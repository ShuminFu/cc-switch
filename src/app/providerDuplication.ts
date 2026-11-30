import type { Provider } from "@/types";
import { deepClone } from "@/utils/deepClone";

// REF-20：复制供应商的纯逻辑（从 App.tsx 抽出，便于单测）。

export type DuplicatedProvider = Omit<Provider, "id" | "createdAt"> & {
  providerKey?: string;
  addToLive?: boolean;
};

/** 副本紧跟在原供应商之后（sortIndex + 1），配置与 meta 深拷贝 */
export function buildDuplicateProvider(provider: Provider): DuplicatedProvider {
  return {
    name: `${provider.name} copy`,
    settingsConfig: deepClone(provider.settingsConfig),
    websiteUrl: provider.websiteUrl,
    category: provider.category,
    sortIndex:
      provider.sortIndex !== undefined ? provider.sortIndex + 1 : undefined,
    meta: provider.meta ? deepClone(provider.meta) : undefined,
    icon: provider.icon,
    iconColor: provider.iconColor,
  };
}

/** `<key>-copy`，冲突时依次尝试 `<key>-copy-2`、`-3` … */
export function generateUniqueProviderCopyKey(
  originalKey: string,
  existingKeys: string[],
): string {
  const baseKey = `${originalKey}-copy`;
  if (!existingKeys.includes(baseKey)) {
    return baseKey;
  }
  let counter = 2;
  while (existingKeys.includes(`${baseKey}-${counter}`)) {
    counter++;
  }
  return `${baseKey}-${counter}`;
}

/** 为副本腾出位置：sortIndex ≥ 新位置的其他供应商整体后移一位 */
export function sortIndexShiftForCopy(
  providers: Record<string, Provider>,
  original: Provider,
  newSortIndex: number,
): { id: string; sortIndex: number }[] {
  return Object.values(providers)
    .filter(
      (p) =>
        p.sortIndex !== undefined &&
        p.sortIndex >= newSortIndex &&
        p.id !== original.id,
    )
    .map((p) => ({ id: p.id, sortIndex: p.sortIndex! + 1 }));
}
