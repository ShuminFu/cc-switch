import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { FilterX } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  DEFAULT_PROVIDER_FILTERS,
  isFilterActive,
  type MembershipFilter,
  type ProviderFilters,
} from "./providerFilters";

interface ProviderFilterBarProps {
  /** 生效中的筛选（已剔除不可见组），用于高亮与「清除」按钮 */
  filters: ProviderFilters;
  onChange: (next: ProviderFilters) => void;
  categories: string[];
  showConfigFilter: boolean;
  showFailoverFilter: boolean;
  /** 筛选后 / 全部数量 */
  visibleCount: number;
  totalCount: number;
  /** 右侧附加控件（批量选择开关等） */
  trailing?: ReactNode;
}

function Chip({
  pressed,
  onClick,
  children,
}: {
  pressed: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      onClick={onClick}
      className={cn(
        "h-6 rounded-full px-2.5 text-xs transition-colors whitespace-nowrap focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
        pressed
          ? "bg-primary text-primary-foreground"
          : "bg-muted text-muted-foreground hover:bg-muted/70 hover:text-foreground",
      )}
    >
      {children}
    </button>
  );
}

function MembershipGroup({
  label,
  value,
  onChange,
  inLabel,
  outLabel,
}: {
  label: string;
  value: MembershipFilter;
  onChange: (value: MembershipFilter) => void;
  inLabel: string;
  outLabel: string;
}) {
  const { t } = useTranslation();
  return (
    <div role="group" aria-label={label} className="flex items-center gap-1">
      <span className="text-xs text-muted-foreground" aria-hidden>
        {label}
      </span>
      <Chip pressed={value === "all"} onClick={() => onChange("all")}>
        {t("providerFilter.all")}
      </Chip>
      <Chip pressed={value === "in"} onClick={() => onChange("in")}>
        {inLabel}
      </Chip>
      <Chip pressed={value === "out"} onClick={() => onChange("out")}>
        {outLabel}
      </Chip>
    </div>
  );
}

/** 供应商列表上方的常驻筛选栏（UX-F5），状态由调用方按应用持久化 */
export function ProviderFilterBar({
  filters,
  onChange,
  categories,
  showConfigFilter,
  showFailoverFilter,
  visibleCount,
  totalCount,
  trailing,
}: ProviderFilterBarProps) {
  const { t } = useTranslation();
  const showCategory = categories.length > 1;
  const active = isFilterActive(filters);

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
      {showCategory && (
        <div
          role="group"
          aria-label={t("providerFilter.categoryLabel")}
          className="flex flex-wrap items-center gap-1"
        >
          <Chip
            pressed={filters.category === "all"}
            onClick={() => onChange({ ...filters, category: "all" })}
          >
            {t("providerFilter.all")}
          </Chip>
          {categories.map((category) => (
            <Chip
              key={category}
              pressed={filters.category === category}
              onClick={() => onChange({ ...filters, category })}
            >
              {t(`providerFilter.category.${category}`, {
                defaultValue: category,
              })}
            </Chip>
          ))}
        </div>
      )}
      {showConfigFilter && (
        <MembershipGroup
          label={t("providerFilter.configLabel")}
          value={filters.config}
          onChange={(config) => onChange({ ...filters, config })}
          inLabel={t("providerFilter.inConfig")}
          outLabel={t("providerFilter.notInConfig")}
        />
      )}
      {showFailoverFilter && (
        <MembershipGroup
          label={t("providerFilter.failoverLabel")}
          value={filters.failover}
          onChange={(failover) => onChange({ ...filters, failover })}
          inLabel={t("providerFilter.inQueue")}
          outLabel={t("providerFilter.notInQueue")}
        />
      )}
      <div className="ml-auto flex items-center gap-2">
        {active && (
          <>
            <span className="text-xs text-muted-foreground" aria-live="polite">
              {t("providerFilter.showing", {
                visible: visibleCount,
                total: totalCount,
              })}
            </span>
            <Button
              variant="ghost"
              size="sm"
              className="h-6 gap-1 px-2 text-xs"
              onClick={() => onChange(DEFAULT_PROVIDER_FILTERS)}
            >
              <FilterX className="size-3.5" aria-hidden />
              {t("providerFilter.clear")}
            </Button>
          </>
        )}
        {trailing}
      </div>
    </div>
  );
}
