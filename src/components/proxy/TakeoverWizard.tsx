/**
 * 引导式接管向导（UX-F1）
 *
 * 把「代理开关 → 确认 → 逐应用接管 → 故障转移开关 → 构建队列」合并为：
 * 1. 启动本地代理；2. 选择要接管的应用；3. 选择故障转移供应商；4. 状态核对。
 * 每一步都可「全部恢复」：停止代理并恢复所有已接管的配置。
 * 只调用现有命令，不引入新的后端行为。
 */
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { CheckCircle2, Circle, Loader2, Undo2, XCircle } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";
import { notifyError } from "@/lib/errors/notify";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { useProvidersQuery } from "@/lib/query/queries";
import { failoverApi } from "@/lib/api/failover";
import { proxyApi } from "@/lib/api/proxy";
import { queryKeys } from "@/lib/query/keys";
import type { AppId } from "@/lib/api";

/** 支持故障转移队列的应用 */
export const WIZARD_APPS = ["claude", "codex", "gemini"] as const;
export type WizardApp = (typeof WIZARD_APPS)[number];

const APP_LABEL: Record<WizardApp, string> = {
  claude: "Claude",
  codex: "Codex",
  gemini: "Gemini",
};

type Step = 0 | 1 | 2 | 3;

interface TakeoverWizardProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** 首次启动代理前记录用户已确认（与设置页的确认对话框一致） */
  onProxyConfirmed?: () => Promise<unknown> | void;
}

function FailoverPicker({
  app,
  selected,
  onChange,
}: {
  app: WizardApp;
  selected: Set<string>;
  onChange: (next: Set<string>) => void;
}) {
  const { t } = useTranslation();
  const { data } = useProvidersQuery(app as AppId);
  const providers = Object.values(data?.providers ?? {}).sort(
    (a, b) => (a.sortIndex ?? 999999) - (b.sortIndex ?? 999999),
  );
  if (providers.length === 0) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("takeoverWizard.noProviders")}
      </p>
    );
  }
  return (
    <ul className="space-y-1">
      {providers.map((p) => {
        const id = `wizard-${app}-${p.id}`;
        return (
          <li key={p.id} className="flex items-center gap-2">
            <Checkbox
              id={id}
              checked={selected.has(p.id)}
              onCheckedChange={(checked) => {
                const next = new Set(selected);
                if (checked) next.add(p.id);
                else next.delete(p.id);
                onChange(next);
              }}
            />
            <Label htmlFor={id} className="text-sm font-normal">
              {p.name}
            </Label>
          </li>
        );
      })}
    </ul>
  );
}

function CheckItem({ ok, label }: { ok: boolean | null; label: string }) {
  return (
    <li className="flex items-center gap-2 text-sm">
      {ok === null ? (
        <Circle className="h-4 w-4 text-muted-foreground" />
      ) : ok ? (
        <CheckCircle2 className="h-4 w-4 text-emerald-500" />
      ) : (
        <XCircle className="h-4 w-4 text-red-500" />
      )}
      <span>{label}</span>
    </li>
  );
}

export function TakeoverWizard({
  open,
  onOpenChange,
  onProxyConfirmed,
}: TakeoverWizardProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const {
    isRunning,
    takeoverStatus,
    startProxyServer,
    stopWithRestore,
    setTakeoverForApp,
  } = useProxyStatus();

  const [step, setStep] = useState<Step>(0);
  const [busy, setBusy] = useState(false);
  const [apps, setApps] = useState<Set<WizardApp>>(new Set());
  const [failoverOn, setFailoverOn] = useState<Record<string, boolean>>({});
  const [queues, setQueues] = useState<Record<string, Set<string>>>({});
  const [initialQueues, setInitialQueues] = useState<
    Record<string, Set<string>>
  >({});
  const [verified, setVerified] = useState<{
    running: boolean;
    takeover: Record<string, boolean>;
    queue: Record<string, number>;
  } | null>(null);

  // 打开时用当前状态预填
  useEffect(() => {
    if (!open) return;
    setStep(isRunning ? 1 : 0);
    setVerified(null);
    const current = new Set<WizardApp>(
      WIZARD_APPS.filter((a) => takeoverStatus?.[a]),
    );
    setApps(current.size > 0 ? current : new Set<WizardApp>(["claude"]));
    void (async () => {
      const q: Record<string, Set<string>> = {};
      const f: Record<string, boolean> = {};
      for (const app of WIZARD_APPS) {
        try {
          const items = await failoverApi.getFailoverQueue(app);
          q[app] = new Set(items.map((i) => i.providerId));
          f[app] = await failoverApi.getAutoFailoverEnabled(app);
        } catch {
          q[app] = new Set();
          f[app] = false;
        }
      }
      setQueues(q);
      setInitialQueues(q);
      setFailoverOn(f);
    })();
    // 仅在打开时预填
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const selectedApps = useMemo(
    () => WIZARD_APPS.filter((a) => apps.has(a)),
    [apps],
  );

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } catch (error) {
      notifyError(t("takeoverWizard.stepFailed"), error);
    } finally {
      setBusy(false);
    }
  };

  const startProxy = () =>
    run(async () => {
      await onProxyConfirmed?.();
      if (!isRunning) await startProxyServer();
      setStep(1);
    });

  const applyApps = () =>
    run(async () => {
      for (const app of WIZARD_APPS) {
        const want = apps.has(app);
        const has = takeoverStatus?.[app] ?? false;
        if (want !== has) {
          await setTakeoverForApp({ appType: app, enabled: want });
        }
      }
      setStep(2);
    });

  const applyFailover = () =>
    run(async () => {
      for (const app of selectedApps) {
        const want = queues[app] ?? new Set<string>();
        const had = initialQueues[app] ?? new Set<string>();
        for (const id of want) {
          if (!had.has(id)) await failoverApi.addToFailoverQueue(app, id);
        }
        for (const id of had) {
          if (!want.has(id)) await failoverApi.removeFromFailoverQueue(app, id);
        }
        const enable = (failoverOn[app] ?? false) && want.size > 0;
        await failoverApi.setAutoFailoverEnabled(app, enable);
        void queryClient.invalidateQueries({
          queryKey: queryKeys.failoverQueue(app),
        });
        void queryClient.invalidateQueries({
          queryKey: queryKeys.autoFailoverEnabled(app),
        });
      }
      setInitialQueues(queues);
      setStep(3);
      await verify();
    });

  const verify = async () => {
    const [status, takeover] = await Promise.all([
      proxyApi.getProxyStatus(),
      proxyApi.getProxyTakeoverStatus(),
    ]);
    const queue: Record<string, number> = {};
    for (const app of selectedApps) {
      try {
        queue[app] = (await failoverApi.getFailoverQueue(app)).length;
      } catch {
        queue[app] = 0;
      }
    }
    setVerified({
      running: status.running,
      takeover: Object.fromEntries(
        selectedApps.map((a) => [a, Boolean(takeover?.[a])]),
      ),
      queue,
    });
  };

  const restoreAll = () =>
    run(async () => {
      await stopWithRestore();
      onOpenChange(false);
    });

  const steps = [
    t("takeoverWizard.steps.proxy"),
    t("takeoverWizard.steps.apps"),
    t("takeoverWizard.steps.failover"),
    t("takeoverWizard.steps.verify"),
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-lg" data-testid="takeover-wizard">
        <DialogHeader>
          <DialogTitle>{t("takeoverWizard.title")}</DialogTitle>
          <DialogDescription>
            {t("takeoverWizard.description")}
          </DialogDescription>
        </DialogHeader>

        <ol className="flex gap-2 text-xs">
          {steps.map((label, i) => (
            <li
              key={label}
              className={cn(
                "flex-1 rounded px-2 py-1 text-center",
                i === step
                  ? "bg-primary/15 font-medium text-primary"
                  : i < step
                    ? "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
                    : "bg-muted/50 text-muted-foreground",
              )}
            >
              {i + 1}. {label}
            </li>
          ))}
        </ol>

        <div className="min-h-[10rem] space-y-3 py-2">
          {step === 0 && (
            <div className="space-y-2 text-sm">
              <p>{t("takeoverWizard.proxyIntro")}</p>
              <p className="text-xs text-muted-foreground">
                {t("confirm.proxy.message")}
              </p>
              <p className="text-xs">
                {isRunning
                  ? t("takeoverWizard.proxyRunning")
                  : t("takeoverWizard.proxyStopped")}
              </p>
            </div>
          )}

          {step === 1 && (
            <div className="space-y-2">
              <p className="text-sm">{t("takeoverWizard.appsIntro")}</p>
              {WIZARD_APPS.map((app) => {
                const id = `wizard-app-${app}`;
                return (
                  <div key={app} className="flex items-center gap-2">
                    <Checkbox
                      id={id}
                      checked={apps.has(app)}
                      onCheckedChange={(checked) => {
                        const next = new Set(apps);
                        if (checked) next.add(app);
                        else next.delete(app);
                        setApps(next);
                      }}
                    />
                    <Label htmlFor={id} className="text-sm font-normal">
                      {APP_LABEL[app]}
                    </Label>
                  </div>
                );
              })}
              <p className="text-xs text-muted-foreground">
                {t("takeoverWizard.appsHint")}
              </p>
            </div>
          )}

          {step === 2 && (
            <div className="max-h-72 space-y-4 overflow-y-auto">
              <p className="text-sm">{t("takeoverWizard.failoverIntro")}</p>
              {selectedApps.length === 0 && (
                <p className="text-xs text-muted-foreground">
                  {t("takeoverWizard.noAppsSelected")}
                </p>
              )}
              {selectedApps.map((app) => (
                <div key={app} className="space-y-2 rounded border p-2">
                  <div className="flex items-center justify-between">
                    <span className="text-sm font-medium">
                      {APP_LABEL[app]}
                    </span>
                    <div className="flex items-center gap-2">
                      <Label
                        htmlFor={`wizard-failover-${app}`}
                        className="text-xs"
                      >
                        {t("takeoverWizard.autoFailover")}
                      </Label>
                      <Switch
                        id={`wizard-failover-${app}`}
                        checked={failoverOn[app] ?? false}
                        onCheckedChange={(v) =>
                          setFailoverOn((prev) => ({ ...prev, [app]: v }))
                        }
                      />
                    </div>
                  </div>
                  <FailoverPicker
                    app={app}
                    selected={queues[app] ?? new Set<string>()}
                    onChange={(next) =>
                      setQueues((prev) => ({ ...prev, [app]: next }))
                    }
                  />
                </div>
              ))}
            </div>
          )}

          {step === 3 && (
            <div className="space-y-2">
              <p className="text-sm">{t("takeoverWizard.verifyIntro")}</p>
              {verified ? (
                <ul className="space-y-1" data-testid="takeover-checklist">
                  <CheckItem
                    ok={verified.running}
                    label={t("takeoverWizard.check.proxy")}
                  />
                  {selectedApps.map((app) => (
                    <CheckItem
                      key={`t-${app}`}
                      ok={verified.takeover[app] ?? false}
                      label={t("takeoverWizard.check.takeover", {
                        app: APP_LABEL[app],
                      })}
                    />
                  ))}
                  {selectedApps
                    .filter((app) => failoverOn[app])
                    .map((app) => (
                      <CheckItem
                        key={`q-${app}`}
                        ok={(verified.queue[app] ?? 0) > 0}
                        label={t("takeoverWizard.check.queue", {
                          app: APP_LABEL[app],
                          n: verified.queue[app] ?? 0,
                        })}
                      />
                    ))}
                </ul>
              ) : (
                <Loader2 className="h-4 w-4 animate-spin text-muted-foreground" />
              )}
            </div>
          )}
        </div>

        <DialogFooter className="flex-row items-center justify-between gap-2 sm:justify-between">
          <Button
            variant="ghost"
            size="sm"
            disabled={busy || !isRunning}
            onClick={() => void restoreAll()}
            className="text-red-600 dark:text-red-400"
          >
            <Undo2 className="mr-1 h-4 w-4" />
            {t("takeoverWizard.restoreAll")}
          </Button>
          <div className="flex gap-2">
            {step > 0 && step < 3 && (
              <Button
                variant="outline"
                size="sm"
                disabled={busy}
                onClick={() => setStep((s) => (s - 1) as Step)}
              >
                {t("common.back")}
              </Button>
            )}
            {step === 0 && (
              <Button
                size="sm"
                disabled={busy}
                onClick={() => void startProxy()}
              >
                {busy && <Loader2 className="mr-1 h-4 w-4 animate-spin" />}
                {isRunning
                  ? t("takeoverWizard.next")
                  : t("takeoverWizard.startProxy")}
              </Button>
            )}
            {step === 1 && (
              <Button
                size="sm"
                disabled={busy}
                onClick={() => void applyApps()}
              >
                {busy && <Loader2 className="mr-1 h-4 w-4 animate-spin" />}
                {t("takeoverWizard.applyApps")}
              </Button>
            )}
            {step === 2 && (
              <Button
                size="sm"
                disabled={busy}
                onClick={() => void applyFailover()}
              >
                {busy && <Loader2 className="mr-1 h-4 w-4 animate-spin" />}
                {t("takeoverWizard.applyFailover")}
              </Button>
            )}
            {step === 3 && (
              <>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={() => void run(verify)}
                >
                  {t("takeoverWizard.recheck")}
                </Button>
                <Button size="sm" onClick={() => onOpenChange(false)}>
                  {t("common.done")}
                </Button>
              </>
            )}
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
