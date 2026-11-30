import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { MoreHorizontal } from "lucide-react";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { Button } from "@/components/ui/button";
import { usePriorityOverflow } from "@/hooks/usePriorityOverflow";
import { cn } from "@/lib/utils";

export interface ToolbarAction {
  id: string;
  /** Lower numbers stay visible longer. */
  priority: number;
  label: string;
  icon: ReactNode;
  onSelect: () => void;
  /** Toolbar rendering; defaults to a ghost icon+label button. */
  render?: () => ReactNode;
  /** Small dot shown on the button (e.g. "new items available"). */
  badge?: boolean;
  title?: string;
}

interface PriorityToolbarProps {
  actions: readonly ToolbarAction[];
  /** Element before the actions that compacts first (the app switcher). */
  lead?: (compact: boolean) => ReactNode;
  /** Classes for the wrapper around the visible actions. */
  actionsClassName?: string;
  className?: string;
}

/**
 * Header toolbar with the priority+ pattern (CCS-731): actions that do not
 * fit move into a keyboard-accessible "…" menu, lowest priority first.
 */
export function PriorityToolbar({
  actions,
  lead,
  actionsClassName,
  className,
}: PriorityToolbarProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const { hidden, leadCompact } = usePriorityOverflow(containerRef, actions, {
    hasLead: Boolean(lead),
  });
  const visible = actions.filter((a) => !hidden.has(a.id));
  const overflow = actions.filter((a) => hidden.has(a.id));

  return (
    <div
      ref={containerRef}
      data-priority-container=""
      className={cn(
        "flex min-w-0 flex-1 items-center justify-end gap-1.5 overflow-hidden",
        className,
      )}
    >
      {lead && (
        <div data-priority-lead="" className="flex shrink-0 items-center">
          {lead(leadCompact)}
        </div>
      )}
      {visible.length > 0 && (
        <div
          className={cn("flex shrink-0 items-center gap-1.5", actionsClassName)}
        >
          {visible.map((action) => (
            <div
              key={action.id}
              data-priority-id={action.id}
              className="flex shrink-0"
            >
              {action.render ? (
                action.render()
              ) : (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={action.onSelect}
                  title={action.title}
                  className="relative hover:bg-black/5 dark:hover:bg-white/5"
                >
                  {action.icon}
                  {action.label}
                  {action.badge && (
                    <span
                      className="absolute top-1 right-1 h-2 w-2 rounded-full bg-green-500"
                      aria-hidden="true"
                    />
                  )}
                </Button>
              )}
            </div>
          ))}
        </div>
      )}
      {overflow.length > 0 && <OverflowMenu actions={overflow} />}
    </div>
  );
}

/**
 * Keyboard-accessible "…" menu (menu button pattern). Built on the popover
 * that is already in the startup chunk instead of Radix DropdownMenu.
 */
function OverflowMenu({ actions }: { actions: readonly ToolbarAction[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  const moveFocus = (event: KeyboardEvent<HTMLDivElement>) => {
    const items = Array.from(
      event.currentTarget.querySelectorAll<HTMLButtonElement>(
        '[role="menuitem"]',
      ),
    );
    const index = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = -1;
    if (event.key === "ArrowDown") next = (index + 1) % items.length;
    else if (event.key === "ArrowUp")
      next = (index - 1 + items.length) % items.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = items.length - 1;
    if (next >= 0) {
      event.preventDefault();
      items[next]?.focus();
    }
  };

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("header.moreActions")}
          aria-haspopup="menu"
          title={t("header.moreActions")}
          className="h-8 w-8 shrink-0 hover:bg-black/5 dark:hover:bg-white/5"
          data-testid="header-overflow"
        >
          <MoreHorizontal className="h-4 w-4" />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        className="w-auto min-w-[10rem] p-1"
        onKeyDown={moveFocus}
      >
        <div role="menu" aria-label={t("header.moreActions")}>
          {actions.map((action) => (
            <button
              key={action.id}
              type="button"
              role="menuitem"
              className="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm outline-none hover:bg-accent focus-visible:bg-accent"
              onClick={() => {
                setOpen(false);
                action.onSelect();
              }}
            >
              {action.icon}
              {action.label}
            </button>
          ))}
        </div>
      </PopoverContent>
    </Popover>
  );
}
