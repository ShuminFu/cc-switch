import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  ChevronRight,
  Download,
  Loader2,
  Plus,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { FetchedModel } from "@/lib/api/model-fetch";
import { ModelDropdown } from "./shared/ModelDropdown";
import {
  routeRoleFromId,
  type RouteRow,
  type RouteRowValues,
} from "./helpers/claudeDesktopRoutes";

interface RouteFetchProps {
  /** Managed-OAuth providers cannot list models with an API key. */
  usesManagedOAuth: boolean;
  fetchedModels: FetchedModel[];
  isFetchingModels: boolean;
  onFetchModels: () => void;
}

/**
 * Proxy mode: the fixed Sonnet / Opus / Fable / Haiku tiers, each mapped to
 * a menu label, an upstream model and a 1M-context flag.
 */
export function ClaudeDesktopProxyRoutes({
  routes,
  updateRoute,
  usesManagedOAuth,
  fetchedModels,
  isFetchingModels,
  onFetchModels,
}: RouteFetchProps & {
  routes: RouteRow[];
  updateRoute: (index: number, patch: Partial<RouteRowValues>) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-3">
      <div className="space-y-1 border-t border-border-default pt-4">
        <div className="flex items-center justify-between">
          <Label>{t("claudeDesktop.routeMapTitle")}</Label>
          {!usesManagedOAuth && (
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={onFetchModels}
              disabled={isFetchingModels}
              className="h-7 gap-1"
            >
              {isFetchingModels ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              {t("providerForm.fetchModels")}
            </Button>
          )}
        </div>
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t("claudeDesktop.routeMapHint")}
        </p>
      </div>

      <div className="hidden grid-cols-[140px_1fr_1fr_116px] gap-2 px-1 text-xs font-medium text-muted-foreground md:grid">
        <span>{t("claudeDesktop.routeModelLabel")}</span>
        <span>{t("claudeDesktop.labelOverrideLabel")}</span>
        <span>{t("claudeDesktop.upstreamModelLabel")}</span>
        <span>{t("claudeDesktop.supports1mLabel")}</span>
      </div>
      {routes.map((route, index) => {
        const role = routeRoleFromId(route.route);
        const roleLabel =
          role === "opus"
            ? t("claudeDesktop.routeRoleOpus", {
                defaultValue: "Opus",
              })
            : role === "haiku"
              ? t("claudeDesktop.routeRoleHaiku", {
                  defaultValue: "Haiku",
                })
              : role === "fable"
                ? t("claudeDesktop.routeRoleFable", {
                    defaultValue: "Fable",
                  })
                : t("claudeDesktop.routeRoleSonnet", {
                    defaultValue: "Sonnet",
                  });
        // Haiku 档示范映射到轻量模型（flash），其余档映射到 pro；
        // 两列占位联动，保持每行「菜单显示名 ↔ 实际请求模型」品牌一致。
        const isHaikuRole = role === "haiku";
        const labelPlaceholder = isHaikuRole
          ? "DeepSeek V4 Flash"
          : "DeepSeek V4 Pro";
        const modelPlaceholder = isHaikuRole
          ? "deepseek-v4-flash"
          : "deepseek-v4-pro";
        return (
          <div
            key={route.rowId}
            className="grid grid-cols-1 gap-2 md:grid-cols-[140px_1fr_1fr_116px]"
          >
            <div className="flex h-9 items-center rounded-md border border-input bg-muted px-3 text-sm font-medium text-muted-foreground">
              {roleLabel}
            </div>
            <Input
              value={route.labelOverride}
              onChange={(event) =>
                updateRoute(index, {
                  labelOverride: event.target.value,
                })
              }
              placeholder={labelPlaceholder}
            />
            <div className="flex gap-1">
              <Input
                value={route.model}
                onChange={(event) =>
                  updateRoute(index, { model: event.target.value })
                }
                placeholder={modelPlaceholder}
                className="flex-1"
              />
              {fetchedModels.length > 0 && (
                <ModelDropdown
                  models={fetchedModels}
                  onSelect={(id) =>
                    updateRoute(index, {
                      model: id,
                      labelOverride: route.labelOverride || id,
                    })
                  }
                />
              )}
            </div>
            <label className="flex h-9 items-center gap-2 text-sm text-muted-foreground">
              <Checkbox
                checked={route.supports1m}
                onCheckedChange={(checked) =>
                  updateRoute(index, {
                    supports1m: checked === true,
                  })
                }
              />
              {t("claudeDesktop.supports1mShort", {
                defaultValue: "1M",
              })}
            </label>
          </div>
        );
      })}
    </div>
  );
}

/** Direct mode: an optional list of Claude-shaped model ids to expose. */
export function ClaudeDesktopDirectModels({
  routes,
  updateRoute,
  onAddRoute,
  onRemoveRoute,
  expanded,
  onExpandedChange,
  usesManagedOAuth,
  fetchedModels,
  isFetchingModels,
  onFetchModels,
}: RouteFetchProps & {
  routes: RouteRow[];
  updateRoute: (index: number, patch: Partial<RouteRowValues>) => void;
  onAddRoute: () => void;
  onRemoveRoute: (index: number) => void;
  expanded: boolean;
  onExpandedChange: (expanded: boolean) => void;
}) {
  const { t } = useTranslation();
  const renderActionButtons = (onAdd: () => void, addLabel: string) => (
    <div className="flex gap-1">
      {!usesManagedOAuth && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={onFetchModels}
          disabled={isFetchingModels}
          className="h-7 gap-1"
        >
          {isFetchingModels ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <Download className="h-3.5 w-3.5" />
          )}
          {t("providerForm.fetchModels")}
        </Button>
      )}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={onAdd}
        className="h-7 gap-1"
      >
        <Plus className="h-3.5 w-3.5" />
        {addLabel}
      </Button>
    </div>
  );

  return (
    <Collapsible open={expanded} onOpenChange={onExpandedChange}>
      <CollapsibleTrigger asChild>
        <Button
          type="button"
          variant={null}
          size="sm"
          className="h-8 gap-1.5 px-0 text-sm font-medium text-foreground hover:opacity-70"
        >
          {expanded ? (
            <ChevronDown className="h-4 w-4" />
          ) : (
            <ChevronRight className="h-4 w-4" />
          )}
          {t("claudeDesktop.directModelListTitle")}
        </Button>
      </CollapsibleTrigger>
      {!expanded && (
        <p className="ml-1 mt-1 text-xs text-muted-foreground">
          {t("claudeDesktop.directModelListCollapsedHint")}
        </p>
      )}
      <CollapsibleContent className="space-y-4 pt-2">
        <div className="space-y-4 rounded-lg border border-border-default p-4">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <p className="flex-1 text-xs leading-relaxed text-muted-foreground">
              {t("claudeDesktop.directModelListHint")}
            </p>
            {renderActionButtons(
              () => onAddRoute(),
              t("claudeDesktop.addModel"),
            )}
          </div>

          {routes.length > 0 ? (
            <div className="space-y-2">
              {routes.map((route, index) => (
                <div
                  key={route.rowId}
                  className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_116px_36px]"
                >
                  <div className="flex gap-1">
                    <Input
                      value={route.route}
                      onChange={(event) =>
                        updateRoute(index, {
                          route: event.target.value,
                        })
                      }
                      placeholder="claude-sonnet-4-6"
                      className="flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) => updateRoute(index, { route: id })}
                      />
                    )}
                  </div>
                  <label className="flex h-9 items-center gap-2 text-sm text-muted-foreground">
                    <Checkbox
                      checked={route.supports1m}
                      onCheckedChange={(checked) =>
                        updateRoute(index, {
                          supports1m: checked === true,
                        })
                      }
                    />
                    {t("claudeDesktop.supports1mShort", {
                      defaultValue: "1M",
                    })}
                  </label>
                  <Button
                    aria-label={t("common.delete")}
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() => onRemoveRoute(index)}
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
              ))}
            </div>
          ) : null}
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
}
