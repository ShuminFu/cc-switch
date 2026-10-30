import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HeaderToolbar, PageHeaderActions } from "@/app/PageHeader";
import { useNavigation } from "@/app/navigation";
import UnifiedMcpPanel, {
  type UnifiedMcpPanelHandle,
} from "@/components/mcp/UnifiedMcpPanel";

const HEADER_BUTTON_CLASS =
  "hover:bg-black/5 disabled:opacity-100 dark:hover:bg-white/5";

/** Unified MCP page with import/add header actions. */
export default function McpRoute() {
  const { t } = useTranslation();
  const { goBack, setNavigationBlocked } = useNavigation();
  const panelRef = useRef<UnifiedMcpPanelHandle>(null);
  // While the panel has an editor open or a write in flight, header actions
  // and shell navigation are blocked (upstream #5967).
  const [busy, setBusy] = useState(false);
  const handleBlockedChange = useCallback(
    (blocked: boolean) => {
      setBusy(blocked);
      setNavigationBlocked(blocked);
    },
    [setNavigationBlocked],
  );
  useEffect(() => () => setNavigationBlocked(false), [setNavigationBlocked]);

  return (
    <>
      <PageHeaderActions>
        <HeaderToolbar>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() => panelRef.current?.openImport()}
            className={HEADER_BUTTON_CLASS}
          >
            <Download className="w-4 h-4 mr-2" />
            {t("mcp.importExisting")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() => panelRef.current?.openAdd()}
            className={HEADER_BUTTON_CLASS}
          >
            <Plus className="w-4 h-4 mr-2" />
            {t("mcp.addMcp")}
          </Button>
        </HeaderToolbar>
      </PageHeaderActions>
      <UnifiedMcpPanel
        ref={panelRef}
        onOpenChange={goBack}
        onInteractionBlockedChange={handleBlockedChange}
      />
    </>
  );
}
