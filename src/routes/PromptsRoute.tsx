import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HeaderToolbar, PageHeaderActions } from "@/app/PageHeader";
import { useNavigation } from "@/app/navigation";
import PromptPanel, {
  type PromptPanelHandle,
  type PromptPrimaryAction,
} from "@/components/prompts/PromptPanel";

const HEADER_BUTTON_CLASS =
  "hover:bg-black/5 disabled:opacity-100 dark:hover:bg-white/5";

/** Prompts page: prompt list for the active app, "add" in the header. */
export default function PromptsRoute() {
  const { t } = useTranslation();
  const { featureApp, goBack, setNavigationBlocked } = useNavigation();
  const panelRef = useRef<PromptPanelHandle>(null);
  const [busy, setBusy] = useState(false);
  // Pi offers prompt templates instead of a single prompt file (upstream #6064).
  const [primaryAction, setPrimaryAction] =
    useState<PromptPrimaryAction>("prompt");
  useEffect(() => () => setNavigationBlocked(false), [setNavigationBlocked]);

  return (
    <>
      <PageHeaderActions>
        <HeaderToolbar>
          {primaryAction && (
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              onClick={() => panelRef.current?.openAdd()}
              className={HEADER_BUTTON_CLASS}
            >
              <Plus className="w-4 h-4 mr-2" />
              {t(
                primaryAction === "template"
                  ? "pi.prompts.newTemplate"
                  : "prompts.add",
              )}
            </Button>
          )}
        </HeaderToolbar>
      </PageHeaderActions>
      <PromptPanel
        ref={panelRef}
        open={true}
        onOpenChange={goBack}
        appId={featureApp}
        onInteractionBlockedChange={setBusy}
        onNavigationBlockedChange={setNavigationBlocked}
        onPrimaryActionChange={setPrimaryAction}
      />
    </>
  );
}
