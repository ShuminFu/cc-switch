/**
 * A model input of the Claude form (CCS-1211): free text plus a picker over
 * the fetched models. Copilot models are grouped by vendor.
 */
import { useTranslation } from "react-i18next";
import { ChevronDown, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { CopilotModel } from "@/lib/api/copilot";
import { ModelInputWithFetch } from "../shared";
import type { ClaudeModelSource } from "./useClaudeModelFetch";

function groupByVendor(models: CopilotModel[]) {
  const grouped: Record<string, CopilotModel[]> = {};
  for (const model of models) {
    const vendor = model.vendor || "Other";
    if (!grouped[vendor]) grouped[vendor] = [];
    grouped[vendor].push(model);
  }
  return grouped;
}

export function ClaudeModelInput({
  id,
  value,
  onChange,
  placeholder,
  source,
}: {
  id: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  source: ClaudeModelSource;
}) {
  const { t } = useTranslation();

  if (source.kind !== "copilot") {
    return (
      <ModelInputWithFetch
        id={id}
        value={value}
        onChange={onChange}
        placeholder={placeholder}
        fetchedModels={source.models}
        isLoading={source.loading}
      />
    );
  }

  const input = (
    <Input
      id={id}
      type="text"
      value={value}
      onChange={(e) => onChange(e.target.value)}
      placeholder={placeholder}
      autoComplete="off"
      className={
        source.models.length > 0 || source.loading ? "flex-1" : undefined
      }
    />
  );

  if (source.models.length > 0) {
    const grouped = groupByVendor(source.models);
    const vendors = Object.keys(grouped).sort();
    return (
      <div className="flex gap-1">
        {input}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              aria-label={t("providerForm.chooseFetchedModel")}
              variant="outline"
              size="icon"
              className="shrink-0"
            >
              <ChevronDown className="h-4 w-4" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="end"
            className="max-h-64 overflow-y-auto z-[200]"
          >
            {vendors.map((vendor, vi) => (
              <div key={vendor}>
                {vi > 0 && <DropdownMenuSeparator />}
                <DropdownMenuLabel>{vendor}</DropdownMenuLabel>
                {grouped[vendor].map((model) => (
                  <DropdownMenuItem
                    key={model.id}
                    onSelect={() => onChange(model.id)}
                  >
                    {model.id}
                  </DropdownMenuItem>
                ))}
              </div>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    );
  }

  if (source.loading) {
    return (
      <div className="flex gap-1">
        {input}
        <Button
          aria-label={t("common.loading")}
          variant="outline"
          size="icon"
          className="shrink-0"
          disabled
        >
          <Loader2 className="h-4 w-4 animate-spin" />
        </Button>
      </div>
    );
  }

  return input;
}
