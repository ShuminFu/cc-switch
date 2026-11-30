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
import type { FetchedModel } from "@/lib/api/model-fetch";
import { ModelInputWithFetch } from "../shared";

interface ClaudeModelInputProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  isCopilotPreset?: boolean;
  isCodexOauthPreset?: boolean;
  copilotModels: CopilotModel[];
  modelsLoading: boolean;
  codexOauthModels: FetchedModel[];
  codexOauthModelsLoading: boolean;
  fetchedModels: FetchedModel[];
  isFetchingModels: boolean;
}

/** Model input: free text plus a dropdown of fetched / Copilot models. */
export function ClaudeModelInput({
  id,
  value,
  onChange: updateValue,
  placeholder,
  isCopilotPreset,
  isCodexOauthPreset,
  copilotModels,
  modelsLoading,
  codexOauthModels,
  codexOauthModelsLoading,
  fetchedModels,
  isFetchingModels,
}: ClaudeModelInputProps) {
  const { t } = useTranslation();

  if (isCodexOauthPreset) {
    return (
      <ModelInputWithFetch
        id={id}
        value={value}
        onChange={updateValue}
        placeholder={placeholder}
        fetchedModels={codexOauthModels}
        isLoading={codexOauthModelsLoading}
      />
    );
  }

  if (isCopilotPreset && copilotModels.length > 0) {
    // 按 vendor 分组
    const grouped: Record<string, CopilotModel[]> = {};
    for (const model of copilotModels) {
      const vendor = model.vendor || "Other";
      if (!grouped[vendor]) grouped[vendor] = [];
      grouped[vendor].push(model);
    }
    const vendors = Object.keys(grouped).sort();

    return (
      <div className="flex gap-1">
        <Input
          id={id}
          type="text"
          value={value}
          onChange={(e) => updateValue(e.target.value)}
          placeholder={placeholder}
          autoComplete="off"
          className="flex-1"
        />
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              aria-label={t("common.moreOptions")}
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
                    onSelect={() => updateValue(model.id)}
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

  if (isCopilotPreset && modelsLoading) {
    return (
      <div className="flex gap-1">
        <Input
          id={id}
          type="text"
          value={value}
          onChange={(e) => updateValue(e.target.value)}
          placeholder={placeholder}
          autoComplete="off"
          className="flex-1"
        />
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

  if (isCopilotPreset) {
    return (
      <Input
        id={id}
        type="text"
        value={value}
        onChange={(e) => updateValue(e.target.value)}
        placeholder={placeholder}
        autoComplete="off"
      />
    );
  }

  // 普通供应商: 使用 ModelInputWithFetch（获取按钮在 section 标题旁）
  return (
    <ModelInputWithFetch
      id={id}
      value={value}
      onChange={updateValue}
      placeholder={placeholder}
      fetchedModels={fetchedModels}
      isLoading={isFetchingModels}
    />
  );
}
