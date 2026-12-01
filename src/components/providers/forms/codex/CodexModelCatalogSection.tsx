/**
 * Codex model mapping / catalog. Independent of the routing takeover: an
 * empty list generates nothing; filled rows generate the compatibility
 * routes (Chat) or model-catalogs.json (native Responses).
 */
import { useTranslation } from "react-i18next";
import { Download, Loader2, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import type { FetchedModel } from "@/lib/api/model-fetch";
import type { CodexCatalogModel } from "@/types";
import { ModelDropdown } from "../shared";
import type { CodexCatalogRow } from "./useCodexCatalogRows";

export function FetchModelsButton({
  onFetch,
  isFetching,
  iconOnly,
}: {
  onFetch: () => void;
  isFetching: boolean;
  iconOnly?: boolean;
}) {
  const { t } = useTranslation();
  const icon = isFetching ? (
    <Loader2
      className={iconOnly ? "h-4 w-4 animate-spin" : "h-3.5 w-3.5 animate-spin"}
    />
  ) : (
    <Download className={iconOnly ? "h-4 w-4" : "h-3.5 w-3.5"} />
  );
  return (
    <Button
      type="button"
      variant="outline"
      size={iconOnly ? "icon" : "sm"}
      onClick={onFetch}
      disabled={isFetching}
      className={iconOnly ? "shrink-0" : "h-7 gap-1"}
      title={t("providerForm.fetchModels")}
      aria-label={iconOnly ? t("providerForm.fetchModels") : undefined}
    >
      {icon}
      {!iconOnly && t("providerForm.fetchModels")}
    </Button>
  );
}

export function CodexModelCatalogSection({
  rows,
  fetchedModels,
  isFetchingModels,
  onFetchModels,
  onAddRow,
  onUpdateRow,
  onRemoveRow,
}: {
  rows: CodexCatalogRow[];
  fetchedModels: FetchedModel[];
  isFetchingModels: boolean;
  onFetchModels: () => void;
  onAddRow: () => void;
  onUpdateRow: (index: number, patch: Partial<CodexCatalogModel>) => void;
  onRemoveRow: (index: number) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <div className="space-y-1">
        <div className="flex items-center justify-between gap-3">
          <FormLabel>{t("codexConfig.modelMappingTitle")}</FormLabel>
          <div className="flex gap-1">
            <FetchModelsButton
              onFetch={onFetchModels}
              isFetching={isFetchingModels}
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={onAddRow}
              className="h-7 gap-1"
            >
              <Plus className="h-3.5 w-3.5" />
              {t("codexConfig.addCatalogModel")}
            </Button>
          </div>
        </div>
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t("codexConfig.modelMappingHint")}
        </p>
      </div>

      {rows.length > 0 && (
        <div className="space-y-2">
          {/* Column headers, md and up. */}
          <div className="hidden grid-cols-[1fr_1fr_140px_36px] gap-2 px-1 text-xs font-medium text-muted-foreground md:grid">
            <span>{t("codexConfig.catalogColumnDisplay")}</span>
            <span>{t("codexConfig.catalogColumnModel")}</span>
            <span>{t("codexConfig.catalogColumnContext")}</span>
            <span />
          </div>

          {rows.map((row, index) => (
            <div
              key={row.rowId}
              className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_1fr_140px_36px]"
            >
              <Input
                value={row.displayName ?? ""}
                onChange={(event) =>
                  onUpdateRow(index, { displayName: event.target.value })
                }
                placeholder={t("codexConfig.catalogDisplayNamePlaceholder")}
                aria-label={t("codexConfig.catalogColumnDisplay")}
              />
              <div className="flex gap-1">
                <Input
                  value={row.model}
                  onChange={(event) =>
                    onUpdateRow(index, { model: event.target.value })
                  }
                  placeholder={t("codexConfig.catalogModelPlaceholder")}
                  aria-label={t("codexConfig.catalogColumnModel")}
                  className="flex-1"
                />
                {fetchedModels.length > 0 && (
                  <ModelDropdown
                    models={fetchedModels}
                    onSelect={(id) =>
                      onUpdateRow(index, {
                        model: id,
                        displayName: row.displayName?.trim()
                          ? row.displayName
                          : id,
                      })
                    }
                  />
                )}
              </div>
              <Input
                type="number"
                min={1}
                inputMode="numeric"
                value={row.contextWindow ?? ""}
                onChange={(event) =>
                  onUpdateRow(index, {
                    contextWindow: event.target.value.replace(/[^\d]/g, ""),
                  })
                }
                placeholder={t("codexConfig.contextWindowPlaceholder")}
                aria-label={t("codexConfig.catalogColumnContext")}
              />
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className="h-9 w-9 text-muted-foreground hover:text-destructive"
                onClick={() => onRemoveRow(index)}
                title={t("common.delete")}
              >
                <Trash2 className="h-4 w-4" />
              </Button>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
