import type { ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import type { Virtualizer } from "@tanstack/react-virtual";
import { MessageSquare, RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";

interface SessionMessageListProps {
  /** 已加载的消息数（分页加载时显示为 N+） */
  count: number;
  hasMore: boolean;
  isLoading: boolean;
  isFetchingMore: boolean;
  /** 滚动容器与虚拟器由页面持有（目录跳转需要） */
  scrollContainerRef: Ref<HTMLDivElement>;
  virtualizer: Virtualizer<HTMLDivElement, Element>;
  renderMessage: (index: number) => ReactNode;
}

/** 会话详情的对话记录列表（REF-22：从 SessionManagerPage 拆出） */
export function SessionMessageList({
  count,
  hasMore,
  isLoading,
  isFetchingMore,
  scrollContainerRef,
  virtualizer,
  renderMessage,
}: SessionMessageListProps) {
  const { t } = useTranslation();
  return (
    <div className="flex-1 min-w-0 flex flex-col">
      <div className="px-4 pt-4 pb-2 min-w-0">
        <div className="flex items-center gap-2">
          <MessageSquare className="size-4 text-muted-foreground" />
          <span className="text-sm font-medium">
            {t("sessionManager.conversationHistory", {
              defaultValue: "对话记录",
            })}
          </span>
          <Badge variant="secondary" className="text-xs">
            {hasMore ? `${count}+` : count}
          </Badge>
          {isFetchingMore && (
            <RefreshCw className="size-3 animate-spin text-muted-foreground" />
          )}
        </div>
      </div>
      <div
        ref={scrollContainerRef}
        className="flex-1 overflow-y-auto px-4 pb-4 min-w-0"
      >
        {isLoading ? (
          <div className="flex items-center justify-center py-12">
            <RefreshCw className="size-5 animate-spin text-muted-foreground" />
          </div>
        ) : count === 0 ? (
          <div className="flex flex-col items-center justify-center py-12 text-center">
            <MessageSquare className="size-8 text-muted-foreground/50 mb-2" />
            <p className="text-sm text-muted-foreground">
              {t("sessionManager.emptySession")}
            </p>
          </div>
        ) : (
          <div
            style={{
              height: virtualizer.getTotalSize(),
              position: "relative",
            }}
          >
            {virtualizer.getVirtualItems().map((virtualRow) => (
              <div
                key={virtualRow.key}
                data-index={virtualRow.index}
                ref={virtualizer.measureElement}
                style={{
                  position: "absolute",
                  top: 0,
                  left: 0,
                  width: "100%",
                  transform: `translateY(${virtualRow.start}px)`,
                }}
              >
                {renderMessage(virtualRow.index)}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
