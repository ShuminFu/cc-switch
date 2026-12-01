import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { KeyRound, Trash2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { mcpApi } from "@/lib/api/mcp";
import type { McpSharedSecretInfo } from "@/lib/api/bindings/mcp";
import { extractErrorMessage } from "@/utils/errorUtils";

const NAME_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,63}$/;

interface Props {
  onClose: () => void;
}

/**
 * 共享密钥（MCP-F2）：值保存在系统钥匙串，MCP 配置中以 `${secret:NAME}` 引用，
 * 多个服务器可共用同一个密钥；只有写入各应用的 live 配置时才替换为真实值。
 */
export function McpSharedSecretsDialog({ onClose }: Props) {
  const { t } = useTranslation();
  const [secrets, setSecrets] = useState<McpSharedSecretInfo[] | null>(null);
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    try {
      setSecrets(await mcpApi.listSharedSecrets());
    } catch (error) {
      toast.error(extractErrorMessage(error));
      setSecrets([]);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const nameValid = NAME_RE.test(name);

  const save = async () => {
    if (!nameValid || !value) return;
    setBusy(true);
    try {
      await mcpApi.setSharedSecret(name, value);
      toast.success(t("mcp.sharedSecrets.saved", { name }));
      setName("");
      setValue("");
      await reload();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (secretName: string) => {
    setBusy(true);
    try {
      await mcpApi.deleteSharedSecret(secretName);
      await reload();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{t("mcp.sharedSecrets.title")}</DialogTitle>
          <DialogDescription>
            {t("mcp.sharedSecrets.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-4 px-6 py-2">
          <div className="max-h-[40vh] space-y-2 overflow-y-auto">
            {secrets === null ? null : secrets.length === 0 ? (
              <p className="text-sm text-muted-foreground">
                {t("mcp.sharedSecrets.empty")}
              </p>
            ) : (
              secrets.map((s) => (
                <div
                  key={s.name}
                  className="flex items-center justify-between gap-3 rounded-md border border-border-default px-3 py-2"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 font-mono text-sm">
                      <KeyRound className="h-3.5 w-3.5 shrink-0" />
                      <span className="truncate">{`\${secret:${s.name}}`}</span>
                    </div>
                    <div className="text-xs text-muted-foreground">
                      {s.hasValue
                        ? t("mcp.sharedSecrets.stored")
                        : t("mcp.sharedSecrets.notSet")}
                      {s.usedBy.length > 0 &&
                        ` · ${t("mcp.sharedSecrets.usedBy", {
                          servers: s.usedBy.join(", "),
                        })}`}
                    </div>
                  </div>
                  <div className="flex shrink-0 gap-1">
                    {!s.hasValue && (
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => setName(s.name)}
                      >
                        {t("mcp.sharedSecrets.setValue")}
                      </Button>
                    )}
                    <Button
                      size="icon"
                      variant="ghost"
                      disabled={busy || s.usedBy.length > 0}
                      title={
                        s.usedBy.length > 0
                          ? t("mcp.sharedSecrets.inUse")
                          : t("common.delete")
                      }
                      aria-label={t("common.delete")}
                      onClick={() => void remove(s.name)}
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </div>
                </div>
              ))
            )}
          </div>
          <div className="grid gap-2 sm:grid-cols-[1fr_1fr_auto]">
            <Input
              aria-label={t("mcp.sharedSecrets.name")}
              placeholder={t("mcp.sharedSecrets.name")}
              value={name}
              onChange={(e) => setName(e.target.value.trim())}
            />
            <Input
              aria-label={t("mcp.sharedSecrets.value")}
              placeholder={t("mcp.sharedSecrets.value")}
              type="password"
              autoComplete="off"
              value={value}
              onChange={(e) => setValue(e.target.value)}
            />
            <Button
              disabled={busy || !nameValid || !value}
              onClick={() => void save()}
            >
              {t("common.save")}
            </Button>
          </div>
          {name !== "" && !nameValid && (
            <p className="text-xs text-red-500">
              {t("mcp.sharedSecrets.invalidName")}
            </p>
          )}
          <p className="text-xs text-muted-foreground">
            {t("mcp.sharedSecrets.hint")}
          </p>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t("common.close")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
