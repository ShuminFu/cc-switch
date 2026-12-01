/**
 * The model and variant pickers of an OMO agent / category row (CCS-1211).
 */
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronsUpDown, X } from "lucide-react";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { cn } from "@/lib/utils";
import type { ModelOption } from "./omoModelStore";

const EMPTY_VARIANT_VALUE = "__cc_switch_omo_variant_empty__";

/** A text input that reports its value on blur only. */
export function DeferredKeyInput({
  value,
  onCommit,
  placeholder,
  className,
}: {
  value: string;
  onCommit: (value: string) => void;
  placeholder?: string;
  className?: string;
}) {
  const [draft, setDraft] = useState(value);

  useEffect(() => {
    setDraft(value);
  }, [value]);

  return (
    <Input
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => {
        if (draft !== value) {
          onCommit(draft);
        }
      }}
      placeholder={placeholder}
      className={className}
    />
  );
}

/**
 * The enabled models, plus the current value when it is not enabled so the
 * picker still shows it.
 */
export function useEffectiveModelOptions(
  modelOptions: ModelOption[],
  currentModel: string,
): ModelOption[] {
  const { t } = useTranslation();
  if (!currentModel) return modelOptions;
  if (modelOptions.some((item) => item.value === currentModel)) {
    return modelOptions;
  }
  return [
    {
      value: currentModel,
      label: t("omo.currentValueNotEnabled", { value: currentModel }),
    },
    ...modelOptions,
  ];
}

export function ModelCombobox({
  value,
  modelOptions,
  recommended,
  onChange,
}: {
  value: string;
  modelOptions: ModelOption[];
  recommended?: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const options = useEffectiveModelOptions(modelOptions, value);

  const selectedLabel = options.find((o) => o.value === value)?.label;

  const selectModelText = t("omo.selectModel");
  const placeholderText = recommended
    ? `${selectModelText} (${t("omo.recommendedHint", { model: recommended })})`
    : selectModelText;

  return (
    <Popover modal open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-haspopup="listbox"
          aria-expanded={open}
          className="flex flex-1 h-8 items-center justify-between whitespace-nowrap rounded-md border border-border-default bg-background px-3 py-1 text-sm shadow-sm ring-offset-background focus:outline-none focus-visible:outline-none focus:border-border-default focus-visible:border-border-default focus:ring-0 focus-visible:ring-0 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <span className={cn("truncate", !value && "text-muted-foreground")}>
            {selectedLabel || placeholderText}
          </span>
          <span className="flex items-center shrink-0 ml-1 gap-0.5">
            {value && (
              <X
                className="h-3.5 w-3.5 opacity-50 hover:opacity-100 cursor-pointer"
                onClick={(e) => {
                  e.stopPropagation();
                  onChange("");
                }}
              />
            )}
            <ChevronsUpDown className="h-3.5 w-3.5 opacity-50" />
          </span>
        </button>
      </PopoverTrigger>
      <PopoverContent
        side="bottom"
        align="start"
        sideOffset={6}
        avoidCollisions={true}
        collisionPadding={8}
        className="z-[1000] w-[var(--radix-popover-trigger-width)] p-0 border-border-default"
      >
        <Command>
          <CommandInput placeholder={t("omo.searchModel")} />
          <CommandList>
            <CommandEmpty>{t("omo.noEnabledModels")}</CommandEmpty>
            <CommandGroup>
              {options.map((option) => (
                <CommandItem
                  key={option.value}
                  value={option.value}
                  keywords={[option.label]}
                  onSelect={() => {
                    onChange(option.value);
                    setOpen(false);
                  }}
                >
                  <Check
                    className={cn(
                      "mr-2 h-4 w-4",
                      value === option.value ? "opacity-100" : "opacity-0",
                    )}
                  />
                  {option.label}
                </CommandItem>
              ))}
            </CommandGroup>
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/**
 * The variant picker; hidden until a model with variants (or a stored
 * variant) is present. A stored variant the model does not offer is listed
 * first and marked unavailable.
 */
export function VariantSelect({
  currentModel,
  currentVariant,
  modelVariantsMap,
  onChange,
}: {
  currentModel: string;
  currentVariant: string;
  modelVariantsMap: Record<string, string[]>;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const modelVariantKeys = currentModel
    ? modelVariantsMap[currentModel] || []
    : [];
  const shouldShow =
    Boolean(currentModel) &&
    (modelVariantKeys.length > 0 || Boolean(currentVariant));

  if (!shouldShow) {
    return null;
  }

  const firstIsUnavailable =
    Boolean(currentVariant) && !modelVariantKeys.includes(currentVariant);
  const variantOptions = firstIsUnavailable
    ? [currentVariant, ...modelVariantKeys]
    : modelVariantKeys;
  const defaultVariantLabel = t("omo.defaultWrapped");
  const getVariantLabel = (variant: string, index: number) =>
    firstIsUnavailable && index === 0
      ? t("omo.currentValueUnavailable", { value: variant })
      : variant;
  const selectedVariantLabel = currentVariant
    ? getVariantLabel(currentVariant, 0)
    : defaultVariantLabel;

  return (
    <Select
      value={currentVariant || EMPTY_VARIANT_VALUE}
      onValueChange={(value) =>
        onChange(value === EMPTY_VARIANT_VALUE ? "" : value)
      }
    >
      <SelectTrigger
        className="w-28 min-w-0 h-8 overflow-hidden text-xs shrink-0"
        title={selectedVariantLabel}
      >
        <span className="min-w-0 flex-1 truncate text-left">
          {selectedVariantLabel}
        </span>
      </SelectTrigger>
      <SelectContent className="max-h-72">
        <SelectItem value={EMPTY_VARIANT_VALUE}>
          {defaultVariantLabel}
        </SelectItem>
        {variantOptions.map((variant, index) => (
          <SelectItem key={`${variant}-${index}`} value={variant}>
            {getVariantLabel(variant, index)}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
