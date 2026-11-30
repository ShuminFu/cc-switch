import type { ReactNode, RefObject } from "react";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE } from "@/lib/platform";

export const HEADER_HEIGHT = 64; // px

interface AppHeaderProps {
  /** 距窗口顶部的偏移（拖拽条高度） */
  top: number;
  /** 左侧：标题 / 品牌 */
  title: ReactNode;
  /** 右侧固定控件（不参与自动收缩） */
  controls?: ReactNode;
  /** 右侧工具栏（宽度不足时由 `toolbarRef` 的观察者切换紧凑模式） */
  toolbar: ReactNode;
  toolbarRef: RefObject<HTMLDivElement>;
}

/**
 * 顶栏外壳（REF-20：自 App.tsx 拆出）：整条可拖动窗口，交互区域标记为 no-drag。
 */
export function AppHeader({
  top,
  title,
  controls,
  toolbar,
  toolbarRef,
}: AppHeaderProps) {
  return (
    <header
      className="fixed z-50 w-full transition-all duration-300 bg-background/80 backdrop-blur-md"
      {...DRAG_REGION_ATTR}
      style={{ ...DRAG_REGION_STYLE, top, height: HEADER_HEIGHT }}
    >
      <div
        className="flex h-full items-center justify-between gap-2 px-6"
        {...DRAG_REGION_ATTR}
        style={{ ...DRAG_REGION_STYLE }}
      >
        <div
          className="flex items-center gap-1"
          style={{ WebkitAppRegion: "no-drag" }}
        >
          {title}
        </div>

        <div className="flex flex-1 min-w-0 items-center justify-end gap-1.5">
          {controls}
          <div
            ref={toolbarRef}
            className="flex flex-1 min-w-0 overflow-x-hidden items-center py-4 pr-2"
          >
            <div
              className="flex shrink-0 items-center gap-1.5 ml-auto"
              style={{ WebkitAppRegion: "no-drag" }}
            >
              {toolbar}
            </div>
          </div>
        </div>
      </div>
    </header>
  );
}
