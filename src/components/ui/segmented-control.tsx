import { useRef, type KeyboardEvent, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export interface SegmentedOption<T extends string | number> {
  value: T;
  label: ReactNode;
  icon?: React.ComponentType<{ className?: string }>;
  /** `lang` of the label, e.g. for language names. */
  lang?: string;
}

/**
 * A row of mutually exclusive options (CCS-1322): a radiogroup whose
 * selected option has `aria-checked`, with a roving tabindex. Arrow keys
 * (and Home / End) move the selection, as in a native radio group.
 */
export function SegmentedControl<T extends string | number>({
  value,
  options,
  onChange,
  label,
  labelledBy,
  disabled,
  className,
  itemClassName = "min-w-[96px]",
}: {
  value: T;
  options: readonly SegmentedOption<T>[];
  onChange: (value: T) => void;
  /** Accessible name of the group (or use `labelledBy`). */
  label?: string;
  labelledBy?: string;
  disabled?: boolean;
  className?: string;
  itemClassName?: string;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const selectedIndex = options.findIndex((o) => o.value === value);
  // With no selection the first option is the tab stop.
  const tabStop = selectedIndex >= 0 ? selectedIndex : 0;

  const select = (index: number) => {
    const option = options[index];
    if (!option) return;
    refs.current[index]?.focus();
    if (option.value !== value) onChange(option.value);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled || options.length === 0) return;
    const last = options.length - 1;
    const from = selectedIndex >= 0 ? selectedIndex : 0;
    let next: number | null = null;
    switch (event.key) {
      case "ArrowRight":
      case "ArrowDown":
        next = from === last ? 0 : from + 1;
        break;
      case "ArrowLeft":
      case "ArrowUp":
        next = from === 0 ? last : from - 1;
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = last;
        break;
    }
    if (next === null) return;
    event.preventDefault();
    select(next);
  };

  return (
    <div
      role="radiogroup"
      aria-label={label}
      aria-labelledby={labelledBy}
      aria-disabled={disabled || undefined}
      className={cn(
        "inline-flex flex-wrap gap-1 rounded-md border border-border-default bg-background p-1",
        className,
      )}
    >
      {options.map((option, index) => {
        const active = index === selectedIndex;
        const Icon = option.icon;
        return (
          <Button
            key={String(option.value)}
            ref={(el) => {
              refs.current[index] = el;
            }}
            type="button"
            role="radio"
            aria-checked={active}
            tabIndex={index === tabStop ? 0 : -1}
            lang={option.lang}
            disabled={disabled}
            size="sm"
            variant={active ? "default" : "ghost"}
            onClick={() => select(index)}
            onKeyDown={onKeyDown}
            className={cn(
              Icon && "gap-1.5",
              itemClassName,
              active
                ? "shadow-sm"
                : "text-muted-foreground hover:text-foreground hover:bg-muted",
            )}
          >
            {Icon && <Icon className="h-3.5 w-3.5" />}
            {option.label}
          </Button>
        );
      })}
    </div>
  );
}
