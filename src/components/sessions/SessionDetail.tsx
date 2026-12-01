import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Copy,
  RefreshCw,
  Play,
  Trash2,
  MessageSquare,
  Clock,
  FolderOpen,
  FileText,
  Eye,
  EyeOff,
} from "lucide-react";
import { useSessionMessagesQuery } from "@/lib/query";
import type { SessionMeta } from "@/types";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Card, CardHeader, CardContent } from "@/components/ui/card";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { ProviderIcon } from "@/components/ProviderIcon";
import { redactSecrets } from "@/utils/redactSecrets";
import { SessionMessageItem } from "./SessionMessageItem";
import { collectToolResults, maskParts } from "./SessionToolParts";
import { SessionAnnotationEditor } from "./SessionAnnotationEditor";
import type { SessionAnnotation } from "@/lib/api/sessions";
import { SessionExportMenu } from "./SessionExportMenu";
import { ResumeWithProviderMenu } from "./ResumeWithProviderMenu";
import { SessionTocDialog, SessionTocSidebar } from "./SessionToc";
import {
  extractCodexPromptPreview,
  formatSessionMessagePreview,
  formatSessionTitle,
  formatTimestamp,
  getBaseName,
  getProviderIconName,
  getProviderLabel,
  shouldHideCodexMessageFromToc,
} from "./utils";

interface SessionDetailProps {
  selectedSession: SessionMeta | null;
  selectedKey: string | null;
  search: string;
  isDeleting: boolean;
  onCopy: (text: string, successMessage: string) => Promise<void>;
  onResume: () => Promise<void>;
  onDelete: (session: SessionMeta) => void;
  /** AG-11: the selected session's pin, note and tags. */
  annotation?: SessionAnnotation;
  onSaveAnnotation?: (annotation: SessionAnnotation) => void;
}

/** Right-hand pane: session metadata, actions and the virtualized transcript. */
export function SessionDetail({
  selectedSession,
  selectedKey,
  search,
  isDeleting,
  onCopy,
  onResume,
  onDelete,
  annotation,
  onSaveAnnotation,
}: SessionDetailProps) {
  const { t } = useTranslation();
  const detailRef = useRef<HTMLDivElement | null>(null);
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const [activeMessageIndex, setActiveMessageIndex] = useState<number | null>(
    null,
  );
  const [tocDialogOpen, setTocDialogOpen] = useState(false);

  // FEAT-05: optional display-time masking of secrets in transcripts.
  const [maskSecrets, setMaskSecrets] = useState<boolean>(
    () => localStorage.getItem("cc-switch-session-mask-secrets") === "1",
  );
  const toggleMaskSecrets = () => {
    setMaskSecrets((prev) => {
      localStorage.setItem("cc-switch-session-mask-secrets", prev ? "0" : "1");
      return !prev;
    });
  };
  const { data: rawMessages = [], isLoading: isLoadingMessages } =
    useSessionMessagesQuery(
      selectedSession?.providerId,
      selectedSession?.sourcePath,
    );
  const messages = useMemo(
    () =>
      maskSecrets
        ? rawMessages.map((m) => ({
            ...m,
            content: redactSecrets(m.content),
            parts: m.parts ? maskParts(m.parts) : undefined,
          }))
        : rawMessages,
    [rawMessages, maskSecrets],
  );
  // AG-10: command output shown next to the command.
  const toolResults = useMemo(() => collectToolResults(messages), [messages]);

  const virtualizer = useVirtualizer({
    count: messages.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: () => 120,
    overscan: 5,
    gap: 12,
  });

  useEffect(() => {
    if (scrollContainerRef.current) {
      scrollContainerRef.current.scrollTop = 0;
    }
  }, [selectedKey]);

  const isCodexSession = selectedSession?.providerId === "codex";

  // 提取用户消息用于目录
  const userMessagesToc = useMemo(() => {
    return messages
      .map((msg, index) => ({ msg, index }))
      .filter(({ msg }) => {
        if (msg.role.toLowerCase() !== "user") return false;
        return !(isCodexSession && shouldHideCodexMessageFromToc(msg.content));
      })
      .map(({ msg, index }) => {
        const previewContent = isCodexSession
          ? extractCodexPromptPreview(msg.content)
          : msg.content;

        return {
          index,
          preview: formatSessionMessagePreview(previewContent),
          ts: msg.ts,
        };
      });
  }, [isCodexSession, messages]);

  const scrollToMessage = (index: number) => {
    virtualizer.scrollToIndex(index, { align: "center", behavior: "smooth" });
    setActiveMessageIndex(index);
    setTocDialogOpen(false);
    setTimeout(() => setActiveMessageIndex(null), 2000);
  };

  const handleMessageCopy = useCallback(
    (content: string) => {
      void onCopy(content, t("sessionManager.messageCopied"));
    },
    [onCopy, t],
  );

  return (
    <Card className="flex flex-col overflow-hidden min-h-0" ref={detailRef}>
      {!selectedSession ? (
        <div className="flex-1 flex flex-col items-center justify-center text-muted-foreground p-8">
          <MessageSquare className="size-12 mb-3 opacity-30" />
          <p className="text-sm">{t("sessionManager.selectSession")}</p>
        </div>
      ) : (
        <>
          {/* 详情头部 */}
          <CardHeader className="py-3 px-4 border-b shrink-0">
            <div className="flex items-start justify-between gap-4">
              {/* 左侧：会话信息 */}
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2 mb-1">
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <span className="shrink-0">
                        <ProviderIcon
                          icon={getProviderIconName(selectedSession.providerId)}
                          name={selectedSession.providerId}
                          size={20}
                        />
                      </span>
                    </TooltipTrigger>
                    <TooltipContent>
                      {getProviderLabel(selectedSession.providerId, t)}
                    </TooltipContent>
                  </Tooltip>
                  <h2 className="text-base font-semibold truncate">
                    {formatSessionTitle(selectedSession)}
                  </h2>
                </div>

                {/* 元信息 */}
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
                  <div className="flex items-center gap-1">
                    <Clock className="size-3" />
                    <span>
                      {formatTimestamp(
                        selectedSession.lastActiveAt ??
                          selectedSession.createdAt,
                      )}
                    </span>
                  </div>
                  {(selectedSession.skippedLines ?? 0) > 0 && (
                    <span className="text-amber-600 dark:text-amber-400">
                      {t("sessionManager.skippedLines", {
                        count: selectedSession.skippedLines,
                      })}
                    </span>
                  )}
                  {selectedSession.projectDir && (
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <button
                          type="button"
                          onClick={() =>
                            void onCopy(
                              selectedSession.projectDir!,
                              t("sessionManager.projectDirCopied"),
                            )
                          }
                          className="flex items-center gap-1 hover:text-foreground transition-colors"
                        >
                          <FolderOpen className="size-3" />
                          <span className="truncate max-w-[200px]">
                            {getBaseName(selectedSession.projectDir)}
                          </span>
                        </button>
                      </TooltipTrigger>
                      <TooltipContent side="bottom" className="max-w-xs">
                        <p className="font-mono text-xs break-all">
                          {selectedSession.projectDir}
                        </p>
                        <p className="text-muted-foreground mt-1">
                          {t("sessionManager.clickToCopyPath")}
                        </p>
                      </TooltipContent>
                    </Tooltip>
                  )}
                  {selectedSession.sourcePath && (
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <button
                          type="button"
                          onClick={() =>
                            void onCopy(
                              selectedSession.sourcePath!,
                              t("sessionManager.sourcePathCopied"),
                            )
                          }
                          className="flex items-center gap-1 hover:text-foreground transition-colors"
                        >
                          <FileText className="size-3 shrink-0" />
                          <span className="font-mono truncate max-w-[200px]">
                            {getBaseName(selectedSession.sourcePath)}
                          </span>
                        </button>
                      </TooltipTrigger>
                      <TooltipContent side="bottom" className="max-w-xs">
                        <p className="font-mono text-xs break-all">
                          {selectedSession.sourcePath}
                        </p>
                        <p className="text-muted-foreground mt-1">
                          {t("sessionManager.clickToCopyPath")}
                        </p>
                      </TooltipContent>
                    </Tooltip>
                  )}
                </div>
                {onSaveAnnotation && (
                  <SessionAnnotationEditor
                    session={selectedSession}
                    annotation={annotation}
                    onSave={onSaveAnnotation}
                  />
                )}
              </div>

              {/* 右侧：操作按钮组 */}
              <div className="flex items-center gap-2 shrink-0">
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      size="icon"
                      variant={maskSecrets ? "secondary" : "ghost"}
                      className="size-8"
                      aria-pressed={maskSecrets}
                      aria-label={t("sessionManager.maskSecrets")}
                      onClick={toggleMaskSecrets}
                    >
                      {maskSecrets ? (
                        <EyeOff className="size-3.5" />
                      ) : (
                        <Eye className="size-3.5" />
                      )}
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    {t("sessionManager.maskSecretsTooltip")}
                  </TooltipContent>
                </Tooltip>
                <SessionExportMenu session={selectedSession} />
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      size="sm"
                      className="gap-1.5"
                      onClick={() => void onResume()}
                      disabled={!selectedSession.resumeCommand}
                    >
                      <Play className="size-3.5" />
                      <span className="hidden sm:inline">
                        {t("sessionManager.resume")}
                      </span>
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    {selectedSession.resumeCommand
                      ? t("sessionManager.resumeTooltip")
                      : t("sessionManager.noResumeCommand")}
                  </TooltipContent>
                </Tooltip>
                <ResumeWithProviderMenu session={selectedSession} />

                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      size="sm"
                      variant="destructive"
                      className="gap-1.5"
                      onClick={() => onDelete(selectedSession)}
                      disabled={!selectedSession.sourcePath || isDeleting}
                    >
                      <Trash2 className="size-3.5" />
                      <span className="hidden sm:inline">
                        {isDeleting
                          ? t("sessionManager.deleting")
                          : t("sessionManager.delete")}
                      </span>
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    {t("sessionManager.deleteTooltip")}
                  </TooltipContent>
                </Tooltip>
              </div>
            </div>

            {/* 恢复命令预览 */}
            {selectedSession.resumeCommand && (
              <div className="mt-3 flex items-center gap-2">
                <div className="flex-1 rounded-md bg-muted/60 px-3 py-1.5 font-mono text-xs text-muted-foreground truncate">
                  {selectedSession.resumeCommand}
                </div>
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button
                      aria-label={t("common.copy")}
                      variant="ghost"
                      size="icon"
                      className="size-7 shrink-0"
                      onClick={() =>
                        void onCopy(
                          selectedSession.resumeCommand!,
                          t("sessionManager.resumeCommandCopied"),
                        )
                      }
                    >
                      <Copy className="size-3.5" />
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    {t("sessionManager.copyCommand")}
                  </TooltipContent>
                </Tooltip>
              </div>
            )}
          </CardHeader>

          {/* 消息列表区域 */}
          <CardContent className="flex-1 min-h-0 p-0">
            <div className="flex h-full min-w-0">
              {/* 消息列表 */}
              <div className="flex-1 min-w-0 flex flex-col">
                <div className="px-4 pt-4 pb-2 min-w-0">
                  <div className="flex items-center gap-2">
                    <MessageSquare className="size-4 text-muted-foreground" />
                    <span className="text-sm font-medium">
                      {t("sessionManager.conversationHistory")}
                    </span>
                    <Badge variant="secondary" className="text-xs">
                      {messages.length}
                    </Badge>
                  </div>
                </div>
                <div
                  ref={scrollContainerRef}
                  className="flex-1 overflow-y-auto px-4 pb-4 min-w-0"
                >
                  {isLoadingMessages ? (
                    <div className="flex items-center justify-center py-12">
                      <RefreshCw className="size-5 animate-spin text-muted-foreground" />
                    </div>
                  ) : messages.length === 0 ? (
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
                          <SessionMessageItem
                            message={messages[virtualRow.index]}
                            isActive={activeMessageIndex === virtualRow.index}
                            searchQuery={search}
                            toolResults={toolResults}
                            onCopy={handleMessageCopy}
                          />
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {/* 右侧目录 - 类似少数派 (大屏幕) */}
              <SessionTocSidebar
                items={userMessagesToc}
                onItemClick={scrollToMessage}
              />
            </div>

            {/* 浮动目录按钮 (小屏幕) */}
            <SessionTocDialog
              items={userMessagesToc}
              onItemClick={scrollToMessage}
              open={tocDialogOpen}
              onOpenChange={setTocDialogOpen}
            />
          </CardContent>
        </>
      )}
    </Card>
  );
}
