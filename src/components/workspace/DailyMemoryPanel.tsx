import { useDarkMode } from "@/hooks/useDarkMode";
import React, {
  useState,
  useEffect,
  useCallback,
  useRef,
  useMemo,
} from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Calendar, Trash2, Plus, Search, X } from "lucide-react";
import { AnimatePresence, motion } from "framer-motion";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import MarkdownEditor from "@/components/MarkdownEditor";
import { useConfirmDiscard } from "@/hooks/useDiscardChangesGuard";
import WorkspaceDirectoryButton from "./WorkspaceDirectoryButton";
import {
  workspaceApi,
  type DailyMemoryFileInfo,
  type DailyMemorySearchResult,
} from "@/lib/api/workspace";
import { useOpenClawWorkspaceDirs } from "@/hooks/useOpenClawWorkspaceDirs";

interface DailyMemoryPanelProps {
  isOpen: boolean;
  onClose: () => void;
}

function getTodayFilename(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}.md`;
}

function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

const DailyMemoryPanel: React.FC<DailyMemoryPanelProps> = ({
  isOpen,
  onClose,
}) => {
  const { t } = useTranslation();

  // List state
  const [files, setFiles] = useState<DailyMemoryFileInfo[]>([]);
  const [loadingList, setLoadingList] = useState(false);

  // Edit state
  const [editingFile, setEditingFile] = useState<string | null>(null);
  const [content, setContent] = useState("");
  // The note as last read or saved; edits that differ are unsaved.
  const [savedContent, setSavedContent] = useState("");
  const [loadingContent, setLoadingContent] = useState(false);
  const [saving, setSaving] = useState(false);

  // Delete state
  const [deletingFile, setDeletingFile] = useState<string | null>(null);
  const workspaceDirs = useOpenClawWorkspaceDirs(isOpen);

  // Search state
  const [searchTerm, setSearchTerm] = useState("");
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  const [searchResults, setSearchResults] = useState<DailyMemorySearchResult[]>(
    [],
  );
  const [searching, setSearching] = useState(false);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const debounceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Request ids: bumped on every new read/search/list load (and when leaving
  // the editor or closing search) so a response that arrives late is dropped
  // instead of landing in another note's editor or replacing newer results.
  const openRequestRef = useRef(0);
  const searchRequestRef = useRef(0);
  const listRequestRef = useRef(0);

  // Dark mode
  const isDarkMode = useDarkMode();

  // Whether we are in active search mode (search open with a non-empty term)
  const isActiveSearch = useMemo(
    () => isSearchOpen && searchTerm.trim().length > 0,
    [isSearchOpen, searchTerm],
  );

  // Debounced search execution
  const executeSearch = useCallback(
    async (query: string) => {
      const requestId = ++searchRequestRef.current;
      if (!query.trim()) {
        setSearchResults([]);
        setSearching(false);
        return;
      }
      setSearching(true);
      try {
        const results = await workspaceApi.searchDailyMemoryFiles(query.trim());
        if (requestId !== searchRequestRef.current) return;
        setSearchResults(results);
      } catch (err) {
        if (requestId !== searchRequestRef.current) return;
        console.error("Failed to search daily memory files:", err);
        toast.error(t("workspace.dailyMemory.searchFailed"));
      } finally {
        // Only the latest query ends the spinner.
        if (requestId === searchRequestRef.current) setSearching(false);
      }
    },
    [t],
  );

  // Handle search input change with debounce
  const handleSearchChange = useCallback(
    (value: string) => {
      setSearchTerm(value);
      if (debounceTimerRef.current) {
        clearTimeout(debounceTimerRef.current);
      }
      debounceTimerRef.current = setTimeout(() => {
        void executeSearch(value);
      }, 300);
    },
    [executeSearch],
  );

  // Open search bar
  const openSearch = useCallback(() => {
    setIsSearchOpen(true);
    // Focus input on next frame
    requestAnimationFrame(() => {
      searchInputRef.current?.focus();
    });
  }, []);

  // Close search bar and clear state
  const closeSearch = useCallback(() => {
    searchRequestRef.current += 1;
    setIsSearchOpen(false);
    setSearchTerm("");
    setSearchResults([]);
    setSearching(false);
    if (debounceTimerRef.current) {
      clearTimeout(debounceTimerRef.current);
    }
  }, []);

  // Keyboard shortcut: Cmd/Ctrl+F to open search, Escape to close
  useEffect(() => {
    if (!isOpen || editingFile) return;

    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "f") {
        e.preventDefault();
        if (!isSearchOpen) {
          openSearch();
        } else {
          searchInputRef.current?.focus();
        }
      }
      if (e.key === "Escape" && isSearchOpen) {
        e.preventDefault();
        closeSearch();
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isOpen, editingFile, isSearchOpen, openSearch, closeSearch]);

  // Clean up debounce timer on unmount
  useEffect(() => {
    return () => {
      if (debounceTimerRef.current) {
        clearTimeout(debounceTimerRef.current);
      }
    };
  }, []);

  // Load file list
  const loadFiles = useCallback(async () => {
    const requestId = ++listRequestRef.current;
    setLoadingList(true);
    try {
      const list = await workspaceApi.listDailyMemoryFiles();
      if (requestId !== listRequestRef.current) return;
      setFiles(list);
    } catch (err) {
      if (requestId !== listRequestRef.current) return;
      console.error("Failed to load daily memory files:", err);
      toast.error(t("workspace.dailyMemory.loadFailed"));
    } finally {
      if (requestId === listRequestRef.current) setLoadingList(false);
    }
  }, [t]);

  useEffect(() => {
    if (isOpen) {
      void loadFiles();
    }
  }, [isOpen, loadFiles]);

  // Open file for editing
  const openFile = useCallback(
    async (filename: string) => {
      const requestId = ++openRequestRef.current;
      setContent("");
      setSavedContent("");
      setLoadingContent(true);
      setEditingFile(filename);
      try {
        const data = await workspaceApi.readDailyMemoryFile(filename);
        if (requestId !== openRequestRef.current) return;
        setContent(data ?? "");
        setSavedContent(data ?? "");
      } catch (err) {
        if (requestId !== openRequestRef.current) return;
        console.error("Failed to read daily memory file:", err);
        toast.error(t("workspace.dailyMemory.loadFailed"));
        setEditingFile(null);
      } finally {
        if (requestId === openRequestRef.current) setLoadingContent(false);
      }
    },
    [t],
  );

  // Open today's note. Always read it from disk instead of trusting the cached
  // list, which can be stale (OpenClaw may have written today's note since it
  // loaded, or the list failed to load): an empty buffer would let Save
  // overwrite that note. A missing file reads as null and opens empty, and
  // nothing is created until the user saves.
  const handleCreateToday = useCallback(
    () => openFile(getTodayFilename()),
    [openFile],
  );

  // Save current file
  const handleSave = useCallback(async () => {
    if (!editingFile) return;
    setSaving(true);
    try {
      await workspaceApi.writeDailyMemoryFile(editingFile, content);
      setSavedContent(content);
      toast.success(t("workspace.saveSuccess"));
    } catch (err) {
      console.error("Failed to save daily memory file:", err);
      toast.error(t("workspace.saveFailed"));
    } finally {
      setSaving(false);
    }
  }, [editingFile, content, t]);

  // Delete file
  const handleDelete = useCallback(async () => {
    if (!deletingFile) return;
    try {
      await workspaceApi.deleteDailyMemoryFile(deletingFile);
      toast.success(t("workspace.dailyMemory.deleteSuccess"));
      // Close this confirm only, not one opened since.
      setDeletingFile((current) => (current === deletingFile ? null : current));
      // If we were editing this file, go back to list
      if (editingFile === deletingFile) {
        setEditingFile(null);
      }
      await loadFiles();
      // Re-trigger search if active
      if (isSearchOpen && searchTerm.trim()) {
        void executeSearch(searchTerm);
      }
    } catch (err) {
      // Keep the confirm dialog open so the user can retry or cancel.
      console.error("Failed to delete daily memory file:", err);
      toast.error(t("workspace.dailyMemory.deleteFailed"));
    }
  }, [
    deletingFile,
    editingFile,
    loadFiles,
    t,
    isSearchOpen,
    searchTerm,
    executeSearch,
  ]);

  // Back from edit mode to list mode — preserve search state
  const handleBackToList = useCallback(() => {
    openRequestRef.current += 1;
    setEditingFile(null);
    setContent("");
    setLoadingContent(false);
    void loadFiles();
    // Re-trigger search if active (file content may have changed)
    if (isSearchOpen && searchTerm.trim()) {
      void executeSearch(searchTerm);
    }
  }, [loadFiles, isSearchOpen, searchTerm, executeSearch]);

  // Close panel entirely — clear search state
  const handleClose = useCallback(() => {
    openRequestRef.current += 1;
    searchRequestRef.current += 1;
    setEditingFile(null);
    setContent("");
    setLoadingContent(false);
    setIsSearchOpen(false);
    setSearchTerm("");
    setSearchResults([]);
    setSearching(false);
    onClose();
  }, [onClose]);

  const isDirty =
    editingFile !== null && !loadingContent && content !== savedContent;
  const { confirmDiscard, confirmDialog } = useConfirmDiscard(isDirty);

  // --- Edit mode ---
  if (editingFile) {
    return (
      <>
        <FullScreenPanel
          isOpen={isOpen}
          title={t("workspace.editing", { filename: editingFile })}
          onClose={() => confirmDiscard(handleBackToList)}
          footer={
            <Button onClick={handleSave} disabled={saving || loadingContent}>
              {saving ? t("common.saving") : t("common.save")}
            </Button>
          }
        >
          {loadingContent ? (
            <div className="flex items-center justify-center h-64 text-muted-foreground">
              {t("prompts.loading")}
            </div>
          ) : (
            <MarkdownEditor
              value={content}
              onChange={setContent}
              darkMode={isDarkMode}
              placeholder={`# ${editingFile}\n\n...`}
              minHeight="calc(100vh - 240px)"
            />
          )}
        </FullScreenPanel>

        <ConfirmDialog
          isOpen={!!deletingFile}
          title={t("workspace.dailyMemory.confirmDeleteTitle")}
          message={t("workspace.dailyMemory.confirmDeleteMessage", {
            date: deletingFile?.replace(".md", "") ?? "",
          })}
          onConfirm={handleDelete}
          onCancel={() => setDeletingFile(null)}
        />
        {confirmDialog}
      </>
    );
  }

  // --- List mode ---
  return (
    <>
      <FullScreenPanel
        isOpen={isOpen}
        title={t("workspace.dailyMemory.title")}
        onClose={handleClose}
      >
        <div className="space-y-4">
          {/* Header with path, search, and create button */}
          <div className="flex items-center justify-between gap-2">
            <WorkspaceDirectoryButton
              subdir="memory"
              path={workspaceDirs?.memory}
            />
            <div className="flex items-center gap-1.5">
              <Button
                variant="ghost"
                size="icon"
                className="h-8 w-8"
                onClick={isSearchOpen ? closeSearch : openSearch}
                title={t("workspace.dailyMemory.searchScopeHint")}
              >
                <Search className="w-4 h-4" />
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={handleCreateToday}
                disabled={loadingList}
                className="gap-1.5"
              >
                <Plus className="w-3.5 h-3.5" />
                {t("workspace.dailyMemory.createToday")}
              </Button>
            </div>
          </div>

          {/* Search bar */}
          <AnimatePresence>
            {isSearchOpen && (
              <motion.div
                initial={{ height: 0, opacity: 0 }}
                animate={{ height: "auto", opacity: 1 }}
                exit={{ height: 0, opacity: 0 }}
                transition={{ duration: 0.15 }}
                className="overflow-hidden"
              >
                <div className="flex items-center gap-2">
                  <div className="relative flex-1">
                    <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 w-3.5 h-3.5 text-muted-foreground pointer-events-none" />
                    <Input
                      ref={searchInputRef}
                      value={searchTerm}
                      onChange={(e) => handleSearchChange(e.target.value)}
                      placeholder={t("workspace.dailyMemory.searchPlaceholder")}
                      className="pl-8 pr-8 h-8 text-sm"
                    />
                    {searchTerm && (
                      <button
                        onClick={() => handleSearchChange("")}
                        className="absolute right-2 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground transition-colors"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={closeSearch}
                    className="text-xs text-muted-foreground h-8 px-2 shrink-0"
                  >
                    {t("workspace.dailyMemory.searchCloseHint")}
                  </Button>
                </div>
              </motion.div>
            )}
          </AnimatePresence>

          {/* Content: search results or normal file list */}
          {isActiveSearch ? (
            // --- Search results ---
            searching ? (
              <div className="flex items-center justify-center h-48 text-muted-foreground">
                {t("workspace.dailyMemory.searching")}
              </div>
            ) : searchResults.length === 0 ? (
              <div className="flex flex-col items-center justify-center h-48 text-muted-foreground gap-3 border-2 border-dashed border-border rounded-xl">
                <Search className="w-10 h-10 opacity-40" />
                <p className="text-sm">
                  {t("workspace.dailyMemory.noSearchResults")}
                </p>
              </div>
            ) : (
              <div className="space-y-2">
                {searchResults.map((result) => (
                  <button
                    key={result.filename}
                    onClick={() => openFile(result.filename)}
                    className="w-full flex items-start gap-3 p-4 rounded-xl border border-border bg-card hover:bg-accent/50 transition-colors text-left group"
                  >
                    <div className="mt-0.5 text-muted-foreground group-hover:text-foreground transition-colors">
                      <Calendar className="w-4 h-4" />
                    </div>
                    <div className="flex-1 min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="font-medium text-sm text-foreground">
                          {result.date}
                        </span>
                        <span className="text-xs text-muted-foreground">
                          {formatFileSize(result.sizeBytes)}
                        </span>
                        {result.matchCount > 0 && (
                          <span className="text-[10px] px-1.5 py-0.5 rounded-full bg-primary/10 text-primary font-medium">
                            {t("workspace.dailyMemory.matchCount", {
                              count: result.matchCount,
                            })}
                          </span>
                        )}
                      </div>
                      {result.snippet && (
                        <p className="text-xs text-muted-foreground mt-1 line-clamp-2 whitespace-pre-line">
                          {result.snippet}
                        </p>
                      )}
                    </div>
                    <div
                      className="opacity-0 group-hover:opacity-100 transition-opacity flex-shrink-0"
                      onClick={(e) => {
                        e.stopPropagation();
                        setDeletingFile(result.filename);
                      }}
                    >
                      <Trash2 className="w-4 h-4 text-muted-foreground hover:text-destructive transition-colors" />
                    </div>
                  </button>
                ))}
              </div>
            )
          ) : // --- Normal file list ---
          loadingList ? (
            <div className="flex items-center justify-center h-48 text-muted-foreground">
              {t("prompts.loading")}
            </div>
          ) : files.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-48 text-muted-foreground gap-3">
              <Calendar className="w-10 h-10 opacity-40" />
              <p className="text-sm">{t("workspace.dailyMemory.empty")}</p>
            </div>
          ) : (
            <div className="space-y-2">
              {files.map((file) => (
                <button
                  key={file.filename}
                  onClick={() => openFile(file.filename)}
                  className="w-full flex items-start gap-3 p-4 rounded-xl border border-border bg-card hover:bg-accent/50 transition-colors text-left group"
                >
                  <div className="mt-0.5 text-muted-foreground group-hover:text-foreground transition-colors">
                    <Calendar className="w-4 h-4" />
                  </div>
                  <div className="flex-1 min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="font-medium text-sm text-foreground">
                        {file.date}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        {formatFileSize(file.sizeBytes)}
                      </span>
                    </div>
                    {file.preview && (
                      <p className="text-xs text-muted-foreground mt-1 line-clamp-2">
                        {file.preview}
                      </p>
                    )}
                  </div>
                  <div
                    className="opacity-0 group-hover:opacity-100 transition-opacity flex-shrink-0"
                    onClick={(e) => {
                      e.stopPropagation();
                      setDeletingFile(file.filename);
                    }}
                  >
                    <Trash2 className="w-4 h-4 text-muted-foreground hover:text-destructive transition-colors" />
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>
      </FullScreenPanel>

      <ConfirmDialog
        isOpen={!!deletingFile}
        title={t("workspace.dailyMemory.confirmDeleteTitle")}
        message={t("workspace.dailyMemory.confirmDeleteMessage", {
          date: deletingFile?.replace(".md", "") ?? "",
        })}
        onConfirm={handleDelete}
        onCancel={() => setDeletingFile(null)}
      />
    </>
  );
};

export default DailyMemoryPanel;
