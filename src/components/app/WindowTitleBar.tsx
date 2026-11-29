import { useTranslation } from "react-i18next";
import { Maximize2, Minimize2, Minus, X } from "lucide-react";
import { Button } from "@/components/ui/button";

interface WindowTitleBarProps {
  height: number;
  /** Draw minimize / maximize / close buttons (Linux custom title bar). */
  showWindowControls: boolean;
  isWindowMaximized: boolean;
  onMinimize: () => Promise<void> | void;
  onToggleMaximize: () => Promise<void> | void;
  onClose: () => Promise<void> | void;
}

/** REF-14: the draggable strip above the header, with optional window buttons. */
export function WindowTitleBar({
  height,
  showWindowControls,
  isWindowMaximized,
  onMinimize,
  onToggleMaximize,
  onClose,
}: WindowTitleBarProps) {
  const { t } = useTranslation();
  return (
    <div
      className="fixed top-0 left-0 right-0 z-[70] flex items-center justify-end px-2"
      data-tauri-drag-region
      style={{ WebkitAppRegion: "drag", height }}
    >
      {showWindowControls && (
        <div
          className="flex items-center gap-1"
          style={{ WebkitAppRegion: "no-drag" }}
        >
          <Button
            variant="ghost"
            size="icon"
            onClick={() => void onMinimize()}
            title={t("header.windowMinimize")}
            className="h-7 w-7"
          >
            <Minus className="w-4 h-4" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            onClick={() => void onToggleMaximize()}
            title={
              isWindowMaximized
                ? t("header.windowRestore")
                : t("header.windowMaximize")
            }
            className="h-7 w-7"
          >
            {isWindowMaximized ? (
              <Minimize2 className="w-4 h-4" />
            ) : (
              <Maximize2 className="w-4 h-4" />
            )}
          </Button>
          <Button
            variant="ghost"
            size="icon"
            onClick={() => void onClose()}
            title={t("header.windowClose")}
            className="h-7 w-7 hover:bg-red-500/15 hover:text-red-500"
          >
            <X className="w-4 h-4" />
          </Button>
        </div>
      )}
    </div>
  );
}
