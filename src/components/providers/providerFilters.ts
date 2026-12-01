import type { Provider } from "@/types";

/**
 * 供应商列表的常驻筛选（UX-F5）：按分类、是否已写入 live 配置（累加模式应用）
 * 与是否在故障转移队列中筛选。纯函数，便于单测；状态按应用持久化在 localStorage。
 */

export type MembershipFilter = "all" | "in" | "out";

export interface ProviderFilters {
  /** "all" 或某个分类；未设置分类的供应商归入 UNCATEGORIZED */
  category: string;
  config: MembershipFilter;
  failover: MembershipFilter;
}

export const UNCATEGORIZED = "none";

export const DEFAULT_PROVIDER_FILTERS: ProviderFilters = {
  category: "all",
  config: "all",
  failover: "all",
};

export const providerFiltersStorageKey = (appId: string) =>
  `cc-switch.filters.providers.${appId}`;

const MEMBERSHIP_VALUES: readonly MembershipFilter[] = ["all", "in", "out"];

const asMembership = (value: unknown): MembershipFilter =>
  MEMBERSHIP_VALUES.includes(value as MembershipFilter)
    ? (value as MembershipFilter)
    : "all";

/** 解析持久化的值；任何异常字段都回退为默认值 */
export function parseProviderFilters(raw: unknown): ProviderFilters {
  if (!raw || typeof raw !== "object") return DEFAULT_PROVIDER_FILTERS;
  const value = raw as Record<string, unknown>;
  return {
    category:
      typeof value.category === "string" && value.category
        ? value.category
        : "all",
    config: asMembership(value.config),
    failover: asMembership(value.failover),
  };
}

export const providerCategoryOf = (provider: Provider): string =>
  provider.category ?? UNCATEGORIZED;

/** 列表中出现过的分类（保持首次出现的顺序） */
export function availableCategories(providers: Provider[]): string[] {
  const seen: string[] = [];
  for (const provider of providers) {
    const category = providerCategoryOf(provider);
    if (!seen.includes(category)) seen.push(category);
  }
  return seen;
}

export interface ProviderFilterContext {
  /** 当前列表里实际存在的分类；只有一个时不显示分类筛选 */
  categories: string[];
  /** 累加模式应用才有「是否在配置中」的概念 */
  supportsConfigFilter: boolean;
  /** 支持故障转移且队列非空时才显示队列筛选 */
  supportsFailoverFilter: boolean;
  isInConfig: (providerId: string) => boolean;
  isInFailoverQueue: (providerId: string) => boolean;
}

/**
 * 实际生效的筛选：当前不可见的筛选组（例如切到不支持的应用、分类已不存在）
 * 一律视为「全部」，避免持久化的旧值让列表莫名变空。
 */
export function effectiveProviderFilters(
  filters: ProviderFilters,
  ctx: Pick<
    ProviderFilterContext,
    "categories" | "supportsConfigFilter" | "supportsFailoverFilter"
  >,
): ProviderFilters {
  return {
    category:
      ctx.categories.length > 1 && ctx.categories.includes(filters.category)
        ? filters.category
        : "all",
    config: ctx.supportsConfigFilter ? filters.config : "all",
    failover: ctx.supportsFailoverFilter ? filters.failover : "all",
  };
}

export const isFilterActive = (filters: ProviderFilters): boolean =>
  filters.category !== "all" ||
  filters.config !== "all" ||
  filters.failover !== "all";

const matchesMembership = (filter: MembershipFilter, member: boolean) =>
  filter === "all" || (filter === "in" ? member : !member);

export function applyProviderFilters(
  providers: Provider[],
  filters: ProviderFilters,
  ctx: ProviderFilterContext,
): Provider[] {
  const effective = effectiveProviderFilters(filters, ctx);
  if (!isFilterActive(effective)) return providers;
  return providers.filter(
    (provider) =>
      (effective.category === "all" ||
        providerCategoryOf(provider) === effective.category) &&
      matchesMembership(effective.config, ctx.isInConfig(provider.id)) &&
      matchesMembership(effective.failover, ctx.isInFailoverQueue(provider.id)),
  );
}
