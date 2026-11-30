import { useEffect, useId, useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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
import {
  Plus,
  ChevronDown,
  ChevronRight,
  Check,
  ChevronsUpDown,
  X,
} from "lucide-react";
import { cn } from "@/lib/utils";
import { EMPTY_VARIANT_VALUE, type ModelOption } from "./omoModelUtils";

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
  const listId = useId();

  const selectedLabel = options.find((o) => o.value === value)?.label;

  const selectModelText = t("omo.selectModel", {
    defaultValue: "Select configured model",
  });
  const placeholderText = recommended
    ? `${selectModelText} (${t("omo.recommendedHint", { model: recommended, defaultValue: "Recommended: {{model}}" })})`
    : selectModelText;

  return (
    <Popover modal open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          role="combobox"
          aria-expanded={open}
          aria-controls={listId}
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
        id={listId}
        side="bottom"
        align="start"
        sideOffset={6}
        avoidCollisions={true}
        collisionPadding={8}
        className="z-[1000] w-[var(--radix-popover-trigger-width)] p-0 border-border-default"
      >
        <Command>
          <CommandInput
            placeholder={t("omo.searchModel", {
              defaultValue: "Search model...",
            })}
          />
          <CommandList>
            <CommandEmpty>
              {t("omo.noEnabledModels", {
                defaultValue: "No configured models",
              })}
            </CommandEmpty>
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

interface VariantSelectProps {
  currentModel: string;
  currentVariant: string;
  modelVariantsMap: Record<string, string[]>;
  onChange: (value: string) => void;
}

/** Variant picker; hidden when the model has no variants and none is set. */
export function VariantSelect({
  currentModel,
  currentVariant,
  modelVariantsMap,
  onChange,
}: VariantSelectProps) {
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
  const defaultVariantLabel = t("omo.defaultWrapped", {
    defaultValue: "(Default)",
  });
  const getVariantLabel = (variant: string, index: number) =>
    firstIsUnavailable && index === 0
      ? t("omo.currentValueUnavailable", {
          value: variant,
          defaultValue: "{{value}} (current value, unavailable)",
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

interface SectionHeaderProps {
  title: string;
  isOpen: boolean;
  onToggle: () => void;
  badge?: ReactNode | string;
  action?: ReactNode;
}

export function SectionHeader({
  title,
  isOpen,
  onToggle,
  badge,
  action,
}: SectionHeaderProps) {
  return (
    <button
      type="button"
      className="flex items-center justify-between w-full py-2 px-3 text-left"
      onClick={onToggle}
    >
      <div className="flex items-center gap-2">
        {isOpen ? (
          <ChevronDown className="h-4 w-4 text-muted-foreground" />
        ) : (
          <ChevronRight className="h-4 w-4 text-muted-foreground" />
        )}
        <Label className="text-sm font-semibold cursor-pointer">{title}</Label>
        {typeof badge === "string" ? (
          <Badge variant="outline" className="text-[10px] h-5">
            {badge}
          </Badge>
        ) : (
          badge
        )}
      </div>
      {action && (
        // Stops the row toggle when interacting with the nested action.
        <div
          role="presentation"
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => e.stopPropagation()}
        >
          {action}
        </div>
      )}
    </button>
  );
}

interface ModelSectionProps extends SectionHeaderProps {
  maxHeightClass?: string;
  children: ReactNode;
}

/** Collapsible bordered section used for agents, categories and other fields. */
export function ModelSection({
  title,
  isOpen,
  onToggle,
  badge,
  action,
  maxHeightClass = "max-h-[5000px]",
  children,
}: ModelSectionProps) {
  return (
    <div className="rounded-lg border border-border/60">
      <SectionHeader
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
}

export function CustomAddButton({ onClick }: { onClick: () => void }) {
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
      {t("omo.custom", { defaultValue: "Custom" })}
    </Button>
  );
}

export function CustomDivider({ label }: { label: string }) {
  return (
    <div className="flex items-center gap-2 py-2">
      <div className="flex-1 border-t border-border/40" />
      <span className="text-[10px] text-muted-foreground">{label}</span>
      <div className="flex-1 border-t border-border/40" />
    </div>
  );
}
