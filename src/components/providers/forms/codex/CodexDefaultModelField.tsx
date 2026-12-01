/**
 * Default model: config.toml's top-level `model`, the model Codex requests
 * at start. Written back to the TOML as typed; empty removes the line (with
 * a mapping, saving falls back to its first row).
 */
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import type { FetchedModel } from "@/lib/api/model-fetch";
import { ModelDropdown } from "../shared";
import { FetchModelsButton } from "./CodexModelCatalogSection";

export function CodexDefaultModelField({
  value,
  onChange,
  suggestions,
  isFetchingModels,
  onFetchModels,
  outsideCatalog,
  onAddToCatalog,
}: {
  value: string;
  onChange: (model: string) => void;
  suggestions: FetchedModel[];
  isFetchingModels: boolean;
  onFetchModels: () => void;
  /** The model is not in the (non-empty) mapping. */
  outsideCatalog: boolean;
  onAddToCatalog: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1.5">
      <FormLabel htmlFor="codexDefaultModel">
        {t("codexConfig.defaultModelLabel")}
      </FormLabel>
      <div className="flex gap-1">
        <Input
          id="codexDefaultModel"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={t("codexConfig.defaultModelPlaceholder")}
          className="flex-1"
        />
        <FetchModelsButton
          iconOnly
          onFetch={onFetchModels}
          isFetching={isFetchingModels}
        />
        {suggestions.length > 0 && (
          <ModelDropdown models={suggestions} onSelect={onChange} />
        )}
      </div>
      <p className="text-xs leading-relaxed text-muted-foreground">
        {t("codexConfig.defaultModelHint")}
      </p>
      {outsideCatalog && (
        <p className="flex flex-wrap items-center gap-x-2 text-xs leading-relaxed text-muted-foreground">
          {t("codexConfig.defaultModelNotInCatalog")}
          <Button
            type="button"
            variant="link"
            size="sm"
            className="h-auto p-0 text-xs"
            onClick={onAddToCatalog}
          >
            {t("codexConfig.addToModelMapping")}
          </Button>
        </p>
      )}
    </div>
  );
}
