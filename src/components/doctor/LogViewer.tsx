import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Copy, FolderOpen, Loader2, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { doctorApi, type LogLine, type LogTail } from "@/lib/api/doctor";
import { settingsApi, type LogConfig } from "@/lib/api/settings";
import { copyText } from "@/lib/clipboard";
import { notifyError } from "@/lib/errors/notify";
import { cn } from "@/lib/utils";

const LEVELS = ["error", "warn", "info", "debug", "trace"] as const;
/** "复制最近 200 行" */
const COPY_LINES = 200;
const AUTO_REFRESH_MS = 3000;

const levelClass = (level: string | null) => {
  switch (level) {
    case "ERROR":
      return "text-red-500";
    case "WARN":
      return "text-amber-500";
    case "DEBUG":
    case "TRACE":
      return "text-muted-foreground";
    default:
      return "";
  }
};

const formatLogLine = (line: LogLine) =>
  [
    line.timestamp,
    line.level ? `[${line.level}]` : null,
    line.target ? `[${line.target}]` : null,
    line.message,
  ]
    .filter(Boolean)
    .join(" ");

/**
 * 应用内日志查看（PLAT-F2）：按级别过滤、搜索、自动刷新尾部、运行时调整日志级别，
 * 一键复制最近 200 行。后端返回的内容已脱敏。
 */
export function LogViewer() {
  const { t } = useTranslation();
  const [minLevel, setMinLevel] = useState<string>("info");
  const [search, setSearch] = useState("");
  const [previous, setPrevious] = useState(false);
  const [follow, setFollow] = useState(false);
  const [tail, setTail] = useState<LogTail | null>(null);
  const [loading, setLoading] = useState(false);
  const [logConfig, setLogConfig] = useState<LogConfig | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const next = await doctorApi.readLog({
        minLevel,
        search: search.trim() || null,
        limit: 1000,
        source: previous ? "previous" : "current",
      });
      setTail(next);
    } catch (error) {
      notifyError(t("doctor.logs.loadFailed"), error);
    } finally {
      setLoading(false);
    }
  }, [minLevel, search, previous, t]);

  useEffect(() => {
    const handle = setTimeout(() => void load(), 250);
    return () => clearTimeout(handle);
  }, [load]);

  useEffect(() => {
    if (!follow || previous) return;
    const handle = setInterval(() => void load(), AUTO_REFRESH_MS);
    return () => clearInterval(handle);
  }, [follow, previous, load]);

  useEffect(() => {
    settingsApi
      .getLogConfig()
      .then(setLogConfig)
      .catch(() => {
        // 非 Tauri 环境：不显示级别切换
      });
  }, []);

  const changeRuntimeLevel = async (level: string) => {
    if (!logConfig) return;
    const next = { ...logConfig, level: level as LogConfig["level"] };
    const prev = logConfig;
    setLogConfig(next);
    try {
      await settingsApi.setLogConfig(next);
      toast.success(t("doctor.logs.levelChanged", { level }));
    } catch (error) {
      setLogConfig(prev);
      notifyError(t("doctor.logs.levelChangeFailed"), error);
    }
  };

  const copyRecent = async () => {
    const lines = (tail?.lines ?? []).slice(-COPY_LINES).map(formatLogLine);
    try {
      await copyText(lines.join("\n"));
      toast.success(t("doctor.logs.copied", { count: lines.length }));
    } catch (error) {
      notifyError(t("doctor.logs.copyFailed"), error);
    }
  };

  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <h4 className="text-sm font-semibold">{t("doctor.logs.title")}</h4>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void load()}
            disabled={loading}
            aria-label={t("doctor.logs.refresh")}
          >
            {loading ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <RefreshCw className="h-4 w-4" />
            )}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => void copyRecent()}
            disabled={!tail?.lines.length}
          >
            <Copy className="mr-1 h-4 w-4" />
            {t("doctor.logs.copy", { count: COPY_LINES })}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() =>
              void settingsApi
                .openAppConfigFolder()
                .catch((error: unknown) =>
                  notifyError(t("doctor.logs.openFolder"), error),
                )
            }
            aria-label={t("doctor.logs.openFolder")}
          >
            <FolderOpen className="h-4 w-4" />
          </Button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-3 text-xs">
        <label className="flex items-center gap-1">
          {t("doctor.logs.filterLevel")}
          <select
            aria-label={t("doctor.logs.filterLevel")}
            className="h-8 rounded-md border border-input bg-background px-2"
            value={minLevel}
            onChange={(e) => setMinLevel(e.target.value)}
          >
            {LEVELS.map((level) => (
              <option key={level} value={level}>
                {level}
              </option>
            ))}
          </select>
        </label>
        <Input
          className="h-8 w-48"
          placeholder={t("doctor.logs.search")}
          aria-label={t("doctor.logs.search")}
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
        <label className="flex items-center gap-1">
          <Switch
            checked={previous}
            onCheckedChange={setPrevious}
            aria-label={t("doctor.logs.previousRun")}
          />
          {t("doctor.logs.previousRun")}
        </label>
        <label className="flex items-center gap-1">
          <Switch
            checked={follow}
            disabled={previous}
            onCheckedChange={setFollow}
            aria-label={t("doctor.logs.follow")}
          />
          {t("doctor.logs.follow")}
        </label>
        {logConfig && (
          <label className="flex items-center gap-1">
            {t("doctor.logs.runtimeLevel")}
            <select
              aria-label={t("doctor.logs.runtimeLevel")}
              className="h-8 rounded-md border border-input bg-background px-2"
              value={logConfig.level}
              disabled={!logConfig.enabled}
              onChange={(e) => void changeRuntimeLevel(e.target.value)}
            >
              {LEVELS.map((level) => (
                <option key={level} value={level}>
                  {level}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>

      <div
        className="max-h-80 overflow-auto rounded-lg border border-border/60 bg-muted/30 p-2 font-mono text-[11px] leading-relaxed"
        data-testid="log-viewer-lines"
      >
        {tail && !tail.exists ? (
          <p className="text-muted-foreground">{t("doctor.logs.noFile")}</p>
        ) : tail && tail.lines.length === 0 ? (
          <p className="text-muted-foreground">{t("doctor.logs.empty")}</p>
        ) : (
          (tail?.lines ?? []).map((line, i) => (
            <div
              key={i}
              className={cn(
                "whitespace-pre-wrap break-all",
                levelClass(line.level),
              )}
            >
              {formatLogLine(line)}
            </div>
          ))
        )}
      </div>
      {tail && (
        <p className="text-xs text-muted-foreground">
          {t("doctor.logs.footer", {
            shown: tail.lines.length,
            matched: tail.matched,
            file: tail.file,
          })}
          {tail.truncated ? ` ${t("doctor.logs.truncated")}` : ""}
        </p>
      )}
    </section>
  );
}
