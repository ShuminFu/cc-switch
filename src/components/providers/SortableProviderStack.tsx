import { Fragment, useCallback, useRef, useState, type ReactNode } from "react";
import {
  DndContext,
  closestCenter,
  type DragEndEvent,
  type SensorDescriptor,
  type SensorOptions,
} from "@dnd-kit/core";
import {
  SortableContext,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import {
  defaultRangeExtractor,
  useVirtualizer,
  type Range,
} from "@tanstack/react-virtual";
import type { Provider } from "@/types";
import { useScrollParent } from "@/hooks/useScrollParent";

/** Longer provider lists are virtualized (AX-04). */
export const VIRTUALIZE_PROVIDERS_AFTER = 40;

const CARD_GAP = 12;

interface SortableProviderStackProps {
  providers: Provider[];
  sensors: SensorDescriptor<SensorOptions>[];
  onDragEnd: (event: DragEndEvent) => void;
  renderCard: (provider: Provider) => ReactNode;
}

/**
 * The sortable provider cards. AX-04: past
 * {@link VIRTUALIZE_PROVIDERS_AFTER} cards only those near the viewport
 * are mounted (the page's scroll container drives the virtualizer). The
 * card being dragged always stays mounted, so dnd-kit keyboard sorting
 * keeps working while the list scrolls under it.
 */
export function SortableProviderStack({
  providers,
  sensors,
  onDragEnd,
  renderCard,
}: SortableProviderStackProps) {
  const listRef = useRef<HTMLDivElement>(null);
  const [activeId, setActiveId] = useState<string | null>(null);
  const virtual = providers.length > VIRTUALIZE_PROVIDERS_AFTER;
  const { scrollElement, scrollMargin } = useScrollParent(listRef, virtual);
  const activeIndex = activeId
    ? providers.findIndex((p) => p.id === activeId)
    : -1;

  const rangeExtractor = useCallback(
    (range: Range) => {
      const indexes = defaultRangeExtractor(range);
      if (activeIndex >= 0 && !indexes.includes(activeIndex)) {
        indexes.push(activeIndex);
        indexes.sort((a, b) => a - b);
      }
      return indexes;
    },
    [activeIndex],
  );

  const virtualizer = useVirtualizer({
    count: virtual ? providers.length : 0,
    getScrollElement: () => scrollElement,
    estimateSize: () => 112,
    getItemKey: (index) => providers[index]?.id ?? index,
    gap: CARD_GAP,
    overscan: 6,
    scrollMargin,
    rangeExtractor,
    initialRect: { width: 800, height: 900 },
  });

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      onDragStart={(event) => setActiveId(String(event.active.id))}
      onDragCancel={() => setActiveId(null)}
      onDragEnd={(event) => {
        setActiveId(null);
        onDragEnd(event);
      }}
    >
      <SortableContext
        items={providers.map((provider) => provider.id)}
        strategy={verticalListSortingStrategy}
      >
        {virtual ? (
          <div
            ref={listRef}
            className="relative w-full"
            style={{ height: virtualizer.getTotalSize() }}
            data-virtualized="true"
          >
            {virtualizer.getVirtualItems().map((item) => (
              <div
                key={item.key}
                data-index={item.index}
                ref={virtualizer.measureElement}
                className="absolute left-0 top-0 w-full"
                style={{
                  transform: `translateY(${item.start - scrollMargin}px)`,
                }}
              >
                {renderCard(providers[item.index])}
              </div>
            ))}
          </div>
        ) : (
          <div ref={listRef} className="space-y-3">
            {providers.map((provider) => (
              <Fragment key={provider.id}>{renderCard(provider)}</Fragment>
            ))}
          </div>
        )}
      </SortableContext>
    </DndContext>
  );
}
