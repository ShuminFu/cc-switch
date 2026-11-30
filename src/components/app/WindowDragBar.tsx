import { useTranslation } from "react-i18next";
import { Maximize2, Minimize2, Minus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { dragStyle, NO_DRAG_STYLE } from "@/lib/dragRegion";

interface WindowDragBarProps {
  height: number;
  showControls: boolean;
  isMaximized: boolean;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onClose: () => void;
}

/** Top drag strip, with optional app-drawn window controls (Linux). */
export function WindowDragBar({
  height,
  showControls,
  isMaximized,
  onMinimize,
  onToggleMaximize,
  onClose,
}: WindowDragBarProps) {
  const { t } = useTranslation();
  const maximizeLabel = isMaximized
    ? t("header.windowRestore")
    : t("header.windowMaximize");

  return (
    <div
      className="fixed top-0 left-0 right-0 z-[70] flex items-center justify-end px-2"
      data-tauri-drag-region
      style={dragStyle({ height })}
    >
      {showControls && (
        <div className="flex items-center gap-1" style={NO_DRAG_STYLE}>
          <Button
            variant="ghost"
            size="icon"
            onClick={onMinimize}
            aria-label={t("header.windowMinimize")}
            title={t("header.windowMinimize")}
            className="h-7 w-7"
          >
            <Minus className="w-4 h-4" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            onClick={onToggleMaximize}
            aria-label={maximizeLabel}
            title={maximizeLabel}
            className="h-7 w-7"
          >
            {isMaximized ? (
              <Minimize2 className="w-4 h-4" />
            ) : (
              <Maximize2 className="w-4 h-4" />
            )}
          </Button>
          <Button
            variant="ghost"
            size="icon"
            onClick={onClose}
            aria-label={t("header.windowClose")}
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
