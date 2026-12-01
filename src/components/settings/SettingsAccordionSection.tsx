/** One collapsible section of a settings tab (CCS-1209). */
import type { ComponentType, ReactNode } from "react";
import {
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion";

export function SettingsAccordionSection({
  value,
  anchor = value,
  icon: Icon,
  iconClass,
  title,
  description,
  badge,
  children,
}: {
  value: string;
  /** Settings-search anchor (CCS-736); defaults to `value`. */
  anchor?: string;
  icon: ComponentType<{ className?: string }>;
  iconClass: string;
  title: string;
  description: string;
  /** Shown at the end of the header row. */
  badge?: ReactNode;
  children: ReactNode;
}) {
  return (
    <AccordionItem
      value={value}
      data-settings-anchor={anchor}
      className="rounded-xl glass-card overflow-hidden"
    >
      <AccordionTrigger className="px-6 py-4 hover:no-underline hover:bg-muted/50 data-[state=open]:bg-muted/50">
        <div className="flex items-center gap-3">
          <Icon className={`h-5 w-5 ${iconClass}`} />
          <div className="text-left">
            <h3 className="text-base font-semibold">{title}</h3>
            <p className="text-sm text-muted-foreground font-normal">
              {description}
            </p>
          </div>
          {badge}
        </div>
      </AccordionTrigger>
      <AccordionContent className="px-6 pb-6 pt-4 border-t border-border/50">
        {children}
      </AccordionContent>
    </AccordionItem>
  );
}
