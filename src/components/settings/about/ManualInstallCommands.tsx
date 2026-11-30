import { useCallback, useState } from "react";
import { ChevronDown, Copy } from "lucide-react";
import { motion } from "framer-motion";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { ONE_CLICK_INSTALL_COMMANDS } from "./toolConfig";

/** Collapsible block with copyable one-click install commands. */
export function ManualInstallCommands() {
  const { t } = useTranslation();
  const [showInstallCommands, setShowInstallCommands] = useState(false);

  const handleCopyInstallCommands = useCallback(async () => {
    try {
      await navigator.clipboard.writeText(ONE_CLICK_INSTALL_COMMANDS);
      toast.success(t("settings.installCommandsCopied"), { closeButton: true });
    } catch (error) {
      console.error("[AboutSection] Failed to copy install commands", error);
      toast.error(t("settings.installCommandsCopyFailed"));
    }
  }, [t]);

  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.3, delay: 0.3 }}
      className="space-y-3"
    >
      <button
        type="button"
        onClick={() => setShowInstallCommands((v) => !v)}
        aria-expanded={showInstallCommands}
        className="flex w-full items-center gap-1.5 px-1 text-sm font-medium text-foreground transition-colors hover:text-primary"
      >
        <ChevronDown
          className={`h-3.5 w-3.5 transition-transform ${
            showInstallCommands ? "" : "-rotate-90"
          }`}
        />
        {t("settings.manualInstallCommands")}
      </button>
      {showInstallCommands && (
        <div className="rounded-xl border border-border bg-gradient-to-br from-card/80 to-card/40 p-4 space-y-3 shadow-sm">
          <div className="flex items-center justify-between gap-2">
            <p className="text-xs text-muted-foreground">
              {t("settings.oneClickInstallHint")}
            </p>
            <Button
              size="sm"
              variant="outline"
              onClick={handleCopyInstallCommands}
              className="h-7 gap-1.5 text-xs"
            >
              <Copy className="h-3.5 w-3.5" />
              {t("common.copy")}
            </Button>
          </div>
          <pre className="text-xs font-mono bg-background/80 px-3 py-2.5 rounded-lg border border-border/60 overflow-x-auto">
            {ONE_CLICK_INSTALL_COMMANDS}
          </pre>
        </div>
      )}
    </motion.div>
  );
}
