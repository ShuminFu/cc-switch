import { useTranslation } from "react-i18next";
import { FileDiff, History } from "lucide-react";
import {
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion";
import { ToggleRow } from "@/components/ui/toggle-row";
import { LiveBackupsPanel } from "./LiveBackupsPanel";
import { ActivityLogPanel } from "./ActivityLogPanel";

interface LiveConfigSettingsSectionsProps {
  previewLiveChanges: boolean;
  onPreviewLiveChangesChange: (value: boolean) => void;
}

function SectionTrigger({
  icon,
  title,
  description,
}: {
  icon: React.ReactNode;
  title: string;
  description: string;
}) {
  return (
    <AccordionTrigger className="px-6 py-4 hover:no-underline hover:bg-muted/50 data-[state=open]:bg-muted/50">
      <div className="flex items-center gap-3">
        {icon}
        <div className="text-left">
          <h3 className="text-base font-semibold">{title}</h3>
          <p className="text-sm text-muted-foreground font-normal">
            {description}
          </p>
        </div>
      </div>
    </AccordionTrigger>
  );
}

/**
 * Settings → Advanced: live-config safety (LIVE-F1 preview toggle, LIVE-F3
 * backup browser) and the activity log (UX-F7). Rendered inside the page's
 * Accordion.
 */
export function LiveConfigSettingsSections({
  previewLiveChanges,
  onPreviewLiveChangesChange,
}: LiveConfigSettingsSectionsProps) {
  const { t } = useTranslation();
  return (
    <>
      <AccordionItem
        value="liveConfig"
        className="rounded-xl glass-card overflow-hidden"
      >
        <SectionTrigger
          icon={<FileDiff className="h-5 w-5 text-violet-500" />}
          title={t("liveConfig.settings.title")}
          description={t("liveConfig.settings.description")}
        />
        <AccordionContent className="px-6 pb-6 pt-4 border-t border-border/50">
          <div className="space-y-4">
            <ToggleRow
              icon={<FileDiff className="h-4 w-4 text-violet-500" />}
              title={t("liveConfig.settings.previewToggle")}
              description={t("liveConfig.settings.previewToggleDescription")}
              checked={previewLiveChanges}
              onCheckedChange={onPreviewLiveChangesChange}
            />
            <h4 className="text-sm font-semibold">
              {t("liveConfig.backups.title")}
            </h4>
            <LiveBackupsPanel />
          </div>
        </AccordionContent>
      </AccordionItem>

      <AccordionItem
        value="activityLog"
        className="rounded-xl glass-card overflow-hidden"
      >
        <SectionTrigger
          icon={<History className="h-5 w-5 text-sky-500" />}
          title={t("liveConfig.activity.title")}
          description={t("liveConfig.activity.subtitle")}
        />
        <AccordionContent className="px-6 pb-6 pt-4 border-t border-border/50">
          <ActivityLogPanel />
        </AccordionContent>
      </AccordionItem>
    </>
  );
}
