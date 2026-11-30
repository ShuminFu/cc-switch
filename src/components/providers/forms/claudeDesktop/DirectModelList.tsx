import type { Dispatch, SetStateAction } from "react";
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
import { ModelDropdown } from "../shared/ModelDropdown";
import { createRouteRow, type RouteRow } from "./routeRows";
import type { RouteEditorProps } from "./ProxyRouteMapEditor";

interface DirectModelListProps extends RouteEditorProps {
  directModelsExpanded: boolean;
  setDirectModelsExpanded: (open: boolean) => void;
  setRoutes: Dispatch<SetStateAction<RouteRow[]>>;
}

/** Direct mode: optional, collapsible list of Claude model ids to expose. */
export function DirectModelList({
  directModelsExpanded,
  setDirectModelsExpanded,
  routes,
  setRoutes,
  updateRoute,
  fetchedModels,
  usesManagedOAuth,
  isFetchingModels,
  handleFetchModels,
}: DirectModelListProps) {
  const { t } = useTranslation();

  const renderActionButtons = (onAdd: () => void, addLabel: string) => (
    <div className="flex gap-1">
      {!usesManagedOAuth && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={handleFetchModels}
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
    <Collapsible
      open={directModelsExpanded}
      onOpenChange={setDirectModelsExpanded}
    >
      <CollapsibleTrigger asChild>
        <Button
          type="button"
          variant={null}
          size="sm"
          className="h-8 gap-1.5 px-0 text-sm font-medium text-foreground hover:opacity-70"
        >
          {directModelsExpanded ? (
            <ChevronDown className="h-4 w-4" />
          ) : (
            <ChevronRight className="h-4 w-4" />
          )}
          {t("claudeDesktop.directModelListTitle")}
        </Button>
      </CollapsibleTrigger>
      {!directModelsExpanded && (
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
              () =>
                setRoutes((current) => [
                  ...current,
                  createRouteRow({
                    route: "",
                    model: "",
                    labelOverride: "",
                    supports1m: false,
                  }),
                ]),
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
                    onClick={() =>
                      setRoutes((current) =>
                        current.filter((_, i) => i !== index),
                      )
                    }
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
