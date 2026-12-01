/**
 * 全局出站代理设置组件
 *
 * 提供配置全局代理的输入界面，支持用户名密码认证。
 */

import { IconButton } from "@/components/ui/icon-button";
import { useState, useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { Loader2, TestTube2, Search, Eye, EyeOff, X } from "lucide-react";
import {
  useGlobalProxyUrl,
  useSetGlobalProxyUrl,
  useTestProxy,
  useScanProxies,
  type DetectedProxy,
} from "@/hooks/useGlobalProxy";
import { SKIP_SAVE, useAutoSave } from "@/hooks/useAutoSave";
import { AutoSaveStatus, FieldError } from "@/components/common/AutoSaveStatus";

const PROXY_SCHEMES = ["http:", "https:", "socks5:", "socks5h:"];

/** UX-08: empty (direct connection) or a URL the backend accepts. */
export function isValidProxyUrl(value: string): boolean {
  if (!value.trim()) return true;
  try {
    const parsed = new URL(value.trim());
    return PROXY_SCHEMES.includes(parsed.protocol) && Boolean(parsed.hostname);
  } catch {
    return false;
  }
}

/** 从完整 URL 提取认证信息 */
function extractAuth(url: string): {
  baseUrl: string;
  username: string;
  password: string;
} {
  if (!url.trim()) return { baseUrl: "", username: "", password: "" };

  try {
    const parsed = new URL(url);
    const username = decodeURIComponent(parsed.username || "");
    const password = decodeURIComponent(parsed.password || "");
    // 移除认证信息，获取基础 URL
    parsed.username = "";
    parsed.password = "";
    return { baseUrl: parsed.toString(), username, password };
  } catch {
    return { baseUrl: url, username: "", password: "" };
  }
}

/** 将认证信息合并到 URL */
function mergeAuth(
  baseUrl: string,
  username: string,
  password: string,
): string {
  if (!baseUrl.trim()) return "";
  if (!username.trim()) return baseUrl;

  try {
    const parsed = new URL(baseUrl);
    // URL 对象的 username/password setter 会自动进行 percent-encoding
    // 不要使用 encodeURIComponent，否则会导致双重编码
    parsed.username = username.trim();
    if (password) {
      parsed.password = password;
    }
    return parsed.toString();
  } catch {
    // URL 解析失败，尝试手动插入（此时需要手动编码）
    const match = baseUrl.match(/^(\w+:\/\/)(.+)$/);
    if (match) {
      const auth = password
        ? `${encodeURIComponent(username.trim())}:${encodeURIComponent(password)}@`
        : `${encodeURIComponent(username.trim())}@`;
      return `${match[1]}${auth}${match[2]}`;
    }
    return baseUrl;
  }
}

/** Saved URL in the form the inputs rebuild it (for change detection). */
function normalizeProxyUrl(value: string): string {
  const { baseUrl, username, password } = extractAuth(value);
  return mergeAuth(baseUrl, username, password);
}

export function GlobalProxySettings() {
  const { t } = useTranslation();
  const { data: savedUrl, isLoading } = useGlobalProxyUrl();
  const setMutation = useSetGlobalProxyUrl();
  const testMutation = useTestProxy();
  const scanMutation = useScanProxies();

  const [url, setUrl] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [detected, setDetected] = useState<DetectedProxy[]>([]);

  // 计算完整 URL（含认证信息）
  const fullUrl = useMemo(
    () => mergeAuth(url, username, password),
    [url, username, password],
  );
  const urlInvalid = !isValidProxyUrl(url);

  const fullUrlRef = useRef(fullUrl);
  fullUrlRef.current = fullUrl;

  // 同步远程配置（本地未保存的编辑不被覆盖）
  const lastSaved = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (savedUrl === undefined) return;
    const prev = lastSaved.current;
    lastSaved.current = normalizeProxyUrl(savedUrl || "");
    if (prev !== undefined && fullUrlRef.current !== prev) return;
    const { baseUrl, username: u, password: p } = extractAuth(savedUrl || "");
    setUrl(baseUrl);
    setUsername(u);
    setPassword(p);
  }, [savedUrl]);

  /**
   * UX-08: the outbound proxy applies to every request at once, so it is
   * committed on blur / Enter / clear / picking a scanned proxy (and on
   * unmount), never mid-typing; an invalid URL is not saved.
   */
  const autoSave = useAutoSave(async () => {
    if (!isValidProxyUrl(url)) return SKIP_SAVE;
    if (fullUrl === (lastSaved.current ?? "")) return SKIP_SAVE;
    await setMutation.mutateAsync(fullUrl);
    lastSaved.current = fullUrl;
  });
  const commitRef = useRef(autoSave.commit);
  commitRef.current = autoSave.commit;
  useEffect(() => () => void commitRef.current(), []);

  // state updates from clear / select land first, then commit
  const { commit } = autoSave;
  const [commitRequest, setCommitRequest] = useState(0);
  useEffect(() => {
    if (commitRequest > 0) void commit();
  }, [commitRequest, commit]);

  const handleTest = async () => {
    if (fullUrl) {
      await testMutation.mutateAsync(fullUrl);
    }
  };

  const handleScan = async () => {
    const result = await scanMutation.mutateAsync();
    setDetected(result);
  };

  const handleSelect = (proxyUrl: string) => {
    const { baseUrl, username: u, password: p } = extractAuth(proxyUrl);
    setUrl(baseUrl);
    setUsername(u);
    setPassword(p);
    setDetected([]);
    setCommitRequest((n) => n + 1);
  };

  const handleClear = () => {
    setUrl("");
    setUsername("");
    setPassword("");
    setCommitRequest((n) => n + 1);
  };

  const commitOnBlur = () => void autoSave.commit();
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Enter") void autoSave.commit();
  };

  // 只在首次加载且无数据时显示加载状态
  if (isLoading && savedUrl === undefined) {
    return (
      <div className="flex items-center justify-center p-4">
        <Loader2 className="h-5 w-5 animate-spin text-muted-foreground" />
      </div>
    );
  }

  return (
    <div className="space-y-3">
      {/* 描述 */}
      <p className="text-sm text-muted-foreground">
        {t("settings.globalProxy.hint")}
      </p>

      {/* 代理地址输入框和按钮 */}
      <div className="flex gap-2">
        <Input
          aria-label={t("settings.globalProxy.label")}
          placeholder="http://127.0.0.1:7890 / socks5://127.0.0.1:1080"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          onBlur={commitOnBlur}
          onKeyDown={handleKeyDown}
          aria-invalid={urlInvalid}
          aria-describedby={urlInvalid ? "global-proxy-url-error" : undefined}
          className="font-mono text-sm flex-1"
        />
        <Button
          variant="outline"
          size="icon"
          disabled={scanMutation.isPending}
          onClick={handleScan}
          title={t("settings.globalProxy.scan")}
        >
          {scanMutation.isPending ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <Search className="h-4 w-4" />
          )}
        </Button>
        <Button
          variant="outline"
          size="icon"
          disabled={!fullUrl || testMutation.isPending}
          onClick={handleTest}
          title={t("settings.globalProxy.test")}
        >
          {testMutation.isPending ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <TestTube2 className="h-4 w-4" />
          )}
        </Button>
        <Button
          variant="outline"
          size="icon"
          disabled={!url && !username && !password}
          onClick={handleClear}
          title={t("settings.globalProxy.clear")}
        >
          <X className="h-4 w-4" />
        </Button>
      </div>
      <FieldError
        id="global-proxy-url-error"
        message={urlInvalid ? t("settings.globalProxy.invalidUrl") : undefined}
      />

      {/* 认证信息：用户名 + 密码（可选） */}
      <div className="flex gap-2">
        <Input
          aria-label={t("settings.globalProxy.username")}
          placeholder={t("settings.globalProxy.username")}
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          onBlur={commitOnBlur}
          onKeyDown={handleKeyDown}
          className="font-mono text-sm flex-1"
        />
        <div className="relative flex-1">
          <Input
            aria-label={t("settings.globalProxy.password")}
            type={showPassword ? "text" : "password"}
            placeholder={t("settings.globalProxy.password")}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            onBlur={commitOnBlur}
            onKeyDown={handleKeyDown}
            className="font-mono text-sm pr-10"
          />
          <IconButton
            label={t(showPassword ? "a11y.hideSecret" : "a11y.showSecret")}
            variant="ghost"
            className="absolute right-0 top-0 h-full px-3 hover:bg-transparent"
            onClick={() => setShowPassword(!showPassword)}
            tabIndex={-1}
          >
            {showPassword ? (
              <EyeOff className="h-4 w-4 text-muted-foreground" />
            ) : (
              <Eye className="h-4 w-4 text-muted-foreground" />
            )}
          </IconButton>
        </div>
      </div>

      <div className="flex items-center justify-between gap-3">
        <p className="text-xs text-muted-foreground">
          {t("common.autoSave.onBlurHint")}
        </p>
        <AutoSaveStatus status={autoSave.status} error={autoSave.error} />
      </div>

      {/* 扫描结果 */}
      {detected.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {detected.map((p) => (
            <Button
              key={p.url}
              variant="secondary"
              size="sm"
              onClick={() => handleSelect(p.url)}
              className="font-mono text-xs"
            >
              {p.url}
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}
