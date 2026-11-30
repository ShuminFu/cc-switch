import { useTranslation } from "react-i18next";
import { Puzzle } from "lucide-react";
import {
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion";
import { McpRegistrySettings } from "./McpRegistrySettings";
import { PluginSettings } from "./PluginSettings";
import { RollbackSettings } from "./RollbackSettings";

/** Settings → Advanced → Extensions (N4: registry, plugins, rollback). */
export function ExtensionsSection() {
  const { t } = useTranslation();
  return (
    <AccordionItem
      value="extensions"
      data-settings-section="extensions"
      className="rounded-xl glass-card overflow-hidden"
    >
      <AccordionTrigger className="px-6 py-4 hover:no-underline hover:bg-muted/50 data-[state=open]:bg-muted/50">
        <div className="flex items-center gap-3">
          <Puzzle className="h-5 w-5 text-violet-500" />
          <div className="text-left">
            <h3 className="text-base font-semibold">
              {t("settings.extensions.title")}
            </h3>
            <p className="text-sm text-muted-foreground font-normal">
              {t("settings.extensions.description")}
            </p>
          </div>
        </div>
      </AccordionTrigger>
      <AccordionContent className="space-y-6 px-6 pb-6 pt-4 border-t border-border/50">
        <McpRegistrySettings />
        <PluginSettings />
        <RollbackSettings />
      </AccordionContent>
    </AccordionItem>
  );
}
