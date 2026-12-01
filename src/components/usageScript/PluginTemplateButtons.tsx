import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Puzzle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  pluginsApi,
  pluginUsageTemplatesKey,
  type PluginUsageTemplate,
} from "@/lib/api/declarativeApps";

interface PluginTemplateButtonsProps {
  /** Code currently in the editor (the matching template is highlighted). */
  currentCode: string;
  onSelect: (template: PluginUsageTemplate) => void;
}

/**
 * CA-20: usage-script templates added by enabled plugins. They are plain
 * scripts and run in the same QuickJS sandbox as hand-written ones.
 */
export function PluginTemplateButtons({
  currentCode,
  onSelect,
}: PluginTemplateButtonsProps) {
  const { t } = useTranslation();
  const { data: templates } = useQuery({
    queryKey: pluginUsageTemplatesKey,
    queryFn: () => pluginsApi.usageTemplates(),
  });
  if (!templates || templates.length === 0) return null;
  return (
    <>
      {templates.map((tpl) => {
        const selected = currentCode === tpl.code;
        return (
          <Button
            key={`${tpl.pluginId}:${tpl.id}`}
            type="button"
            variant={selected ? "default" : "outline"}
            size="sm"
            className={cn(
              "rounded-lg border",
              selected
                ? "shadow-sm"
                : "bg-background text-muted-foreground hover:bg-accent hover:text-accent-foreground",
            )}
            title={t("usageScript.pluginTemplate", {
              plugin: tpl.pluginName,
            })}
            onClick={() => onSelect(tpl)}
          >
            <Puzzle size={12} className="mr-1" />
            {tpl.name}
          </Button>
        );
      })}
    </>
  );
}
