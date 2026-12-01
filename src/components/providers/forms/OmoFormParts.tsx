import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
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
import {
  Check,
  ChevronDown,
  ChevronRight,
  ChevronsUpDown,
  Plus,
  X,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import {
  OMO_BUILTIN_AGENTS,
  OMO_BUILTIN_CATEGORIES,
  OMO_SLIM_BUILTIN_AGENTS,
} from "@/types/omo";

// REF-26: presentational parts of OmoFormFields.
export type ModelOption = { value: string; label: string };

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
      aria-label={placeholder}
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

export const BUILTIN_AGENT_KEYS = new Set(OMO_BUILTIN_AGENTS.map((a) => a.key));
export const BUILTIN_AGENT_KEYS_SLIM = new Set(
  OMO_SLIM_BUILTIN_AGENTS.map((a) => a.key),
);
export const BUILTIN_CATEGORY_KEYS = new Set(
  OMO_BUILTIN_CATEGORIES.map((c) => c.key),
);
export const EMPTY_VARIANT_VALUE = "__cc_switch_omo_variant_empty__";

export function ModelCombobox({
  value,
  options,
  recommended,
  onChange,
}: {
  value: string;
  options: ModelOption[];
  recommended?: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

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
          className="flex flex-1 h-8 items-center justify-between whitespace-nowrap rounded-md border border-border-default bg-background px-3 py-1 text-sm shadow-xs ring-offset-background focus:outline-hidden focus-visible:outline-hidden focus:border-border-default focus-visible:border-border-default focus:ring-0 focus-visible:ring-0 disabled:cursor-not-allowed disabled:opacity-50"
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

/** Variant picker; hidden while the model has no variants. */
export function OmoVariantSelect({
  currentModel,
  currentVariant,
  onChange,
  modelVariantsMap,
}: {
  currentModel: string;
  currentVariant: string;
  onChange: (value: string) => void;
  modelVariantsMap: Record<string, string[]>;
}) {
  const { t } = useTranslation();
  const hasModel = Boolean(currentModel);
  const modelVariantKeys = hasModel ? modelVariantsMap[currentModel] || [] : [];
  const hasVariants = modelVariantKeys.length > 0;
  const shouldShow = hasModel && (hasVariants || Boolean(currentVariant));

  if (!shouldShow) {
    return null;
  }

  const variantKeys = modelVariantsMap[currentModel] || [];
  const variantOptions =
    !currentVariant || variantKeys.includes(currentVariant)
      ? variantKeys
      : [currentVariant, ...variantKeys];
  const firstIsUnavailable =
    Boolean(currentVariant) &&
    !(modelVariantsMap[currentModel] || []).includes(currentVariant);
  const defaultVariantLabel = t("omo.defaultWrapped");
  const getVariantLabel = (variant: string, index: number) =>
    firstIsUnavailable && index === 0
      ? t("omo.currentValueUnavailable", {
          value: variant,
        })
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
        aria-label={t("a11y.modelVariant")}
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

export const OmoSectionHeader = ({
  title,
  isOpen,
  onToggle,
  badge,
  action,
}: {
  title: string;
  isOpen: boolean;
  onToggle: () => void;
  badge?: React.ReactNode | string;
  action?: React.ReactNode;
}) => (
  // The action is a sibling of the toggle button, not nested inside it
  <div className="flex items-center justify-between w-full">
    <button
      type="button"
      aria-expanded={isOpen}
      className="flex flex-1 items-center gap-2 py-2 px-3 text-left"
      onClick={onToggle}
    >
      {isOpen ? (
        <ChevronDown className="h-4 w-4 text-muted-foreground" />
      ) : (
        <ChevronRight className="h-4 w-4 text-muted-foreground" />
      )}
      <span className="text-sm font-semibold cursor-pointer">{title}</span>
      {typeof badge === "string" ? (
        <Badge variant="outline" className="text-[11px] h-5">
          {badge}
        </Badge>
      ) : (
        badge
      )}
    </button>
    {action && <div className="pr-3">{action}</div>}
  </div>
);

export const renderModelSection = ({
  title,
  isOpen,
  onToggle,
  badge,
  action,
  maxHeightClass = "max-h-[5000px]",
  children,
}: {
  title: string;
  isOpen: boolean;
  onToggle: () => void;
  badge?: React.ReactNode | string;
  action?: React.ReactNode;
  maxHeightClass?: string;
  children: React.ReactNode;
}) => (
  <div className="rounded-lg border border-border/60">
    <OmoSectionHeader
      title={title}
      isOpen={isOpen}
      onToggle={onToggle}
      badge={badge}
      action={action}
    />
    <div
      className={cn(
        "overflow-hidden transition-all duration-200",
        isOpen ? `${maxHeightClass} opacity-100` : "max-h-0 opacity-0",
      )}
    >
      <div className="px-3 pb-3">{children}</div>
    </div>
  </div>
);

export function OmoCustomAddButton({ onClick }: { onClick: () => void }) {
  const { t } = useTranslation();
  return (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      className="h-6 text-xs"
      onClick={onClick}
    >
      <Plus className="h-3.5 w-3.5 mr-1" />
      {t("omo.custom")}
    </Button>
  );
}

export const renderCustomDivider = (label: string) => (
  <div className="flex items-center gap-2 py-2">
    <div className="flex-1 border-t border-border/40" />
    <span className="text-[11px] text-muted-foreground">{label}</span>
    <div className="flex-1 border-t border-border/40" />
  </div>
);
