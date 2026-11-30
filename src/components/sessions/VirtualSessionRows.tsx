import { useRef, type ReactNode } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { SessionMeta } from "@/types";

/** 超过该数量才启用虚拟滚动；小列表直接渲染，行为与原来完全一致 */
export const SESSION_LIST_VIRTUALIZE_THRESHOLD = 150;

interface VirtualRowsProps<T> {
  items: T[];
  renderItem: (item: T) => ReactNode;
  getKey: (item: T) => string;
  /** 初始估算行高；实际行高由 measureElement 实测 */
  estimateSize?: (item: T) => number;
}

/**
 * 会话列表的虚拟滚动（PERF-02），平铺模式与分组模式（扁平化的表头/行）共用。
 *
 * 滚动容器是外层 Radix ScrollArea 的 viewport，通过 DOM 向上查找，
 * 不需要改动 ScrollArea 组件本身。行高由 measureElement 实测。
 */
export function VirtualRows<T>({
  items,
  renderItem,
  getKey,
  estimateSize,
}: VirtualRowsProps<T>) {
  const anchorRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () =>
      anchorRef.current?.closest<HTMLElement>(
        "[data-radix-scroll-area-viewport]",
      ) ?? null,
    estimateSize: (index) => estimateSize?.(items[index]) ?? 64,
    overscan: 12,
    gap: 4,
    getItemKey: (index) => getKey(items[index]),
  });

  return (
    <div
      ref={anchorRef}
      style={{ height: virtualizer.getTotalSize(), position: "relative" }}
    >
      {virtualizer.getVirtualItems().map((item) => (
        <div
          key={item.key}
          data-index={item.index}
          ref={virtualizer.measureElement}
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            width: "100%",
            transform: `translateY(${item.start}px)`,
          }}
        >
          {renderItem(items[item.index])}
        </div>
      ))}
    </div>
  );
}

interface VirtualSessionRowsProps {
  sessions: SessionMeta[];
  renderItem: (session: SessionMeta) => ReactNode;
  getKey: (session: SessionMeta) => string;
}

/** 平铺会话列表的虚拟滚动 */
export function VirtualSessionRows({
  sessions,
  renderItem,
  getKey,
}: VirtualSessionRowsProps) {
  return (
    <VirtualRows items={sessions} renderItem={renderItem} getKey={getKey} />
  );
}
