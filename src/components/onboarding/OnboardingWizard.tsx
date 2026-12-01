import { useEffect, useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import {
  CheckCircle2,
  CircleDashed,
  Loader2,
  Sparkles,
  XCircle,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { settingsApi } from "@/lib/api/settings";
import { providersApi } from "@/lib/api/providers";
import { proxyApi } from "@/lib/api/proxy";
import { streamCheckProvider } from "@/lib/api/connectivity-check";
import type { AppId } from "@/lib/api";
import { queryKeys, invalidateProviderScope } from "@/lib/query/keys";
import { useSettingsQuery } from "@/lib/query";
import { useAddProviderMutation } from "@/lib/query/mutations";
import { useAcknowledgeFlag } from "@/hooks/useAcknowledgeFlag";
import { extractErrorMessage } from "@/utils/errorUtils";
import { providerPresets } from "@/config/claudeProviderPresets";
import { cn } from "@/lib/utils";
import {
  ONBOARDING_STEPS,
  loadOnboardingProgress,
  saveOnboardingProgress,
  type OnboardingProgress,
  type OnboardingStep,
} from "./onboardingState";
import { logError } from "@/lib/log";

export type OnboardingCloseReason = "later" | "skip" | "done";

export interface OnboardingWizardProps {
  open: boolean;
  onClose: (reason: OnboardingCloseReason) => void;
  /** Opens a settings tab (e.g. About for CLI install commands). */
  openSettings?: (tab: string) => void;
}

/** CLIs the detect step probes (same names as the About page). */
export const ONBOARDING_TOOLS = [
  "claude",
  "codex",
  "gemini",
  "grok",
  "opencode",
  "openclaw",
] as const;

/** Apps whose existing live config can be imported as a provider. */
const IMPORTABLE_APPS: readonly AppId[] = ["claude", "codex", "gemini"];

type ImportOutcome = "imported" | "nothing" | "failed";

/** Claude Code presets that only need an API key. */
const keyOnlyPresets = () =>
  providerPresets.filter((preset) => {
    if (preset.isOfficial || preset.templateValues) return false;
    const env = (preset.settingsConfig as { env?: Record<string, unknown> })
      .env;
    return Boolean(
      env && (preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN") in env,
    );
  });

/**
 * First-run onboarding wizard (CCS-730): detect installed CLIs → import
 * existing configs → pick a preset and enter a key → optional proxy → test
 * request. Every step can be skipped; "Finish later" resumes at the same
 * step on the next start.
 */
export default function OnboardingWizard({
  open,
  onClose,
  openSettings,
}: OnboardingWizardProps) {
  const { t } = useTranslation();
  const [progress, setProgress] = useState<OnboardingProgress>(
    loadOnboardingProgress,
  );
  const acknowledge = useAcknowledgeFlag("firstRunNoticeConfirmed");

  useEffect(() => {
    saveOnboardingProgress(progress);
  }, [progress]);

  const index = ONBOARDING_STEPS.indexOf(progress.step);
  const goTo = (step: OnboardingStep) =>
    setProgress((prev) => ({ ...prev, step }));
  const next = () =>
    goTo(ONBOARDING_STEPS[Math.min(index + 1, ONBOARDING_STEPS.length - 1)]);
  const back = () => goTo(ONBOARDING_STEPS[Math.max(index - 1, 0)]);

  const finish = async (reason: "skip" | "done") => {
    try {
      await acknowledge();
    } catch (error) {
      logError("[Onboarding] Failed to save firstRunNoticeConfirmed", error);
    }
    saveOnboardingProgress(null);
    onClose(reason);
  };

  const stepTitle = t(`onboarding.steps.${progress.step}.title`);
  const isWelcome = progress.step === "welcome";
  const isDone = progress.step === "done";

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose("later");
      }}
    >
      <DialogContent
        zIndex="top"
        className="max-w-2xl"
        data-testid="onboarding-wizard"
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Sparkles className="h-5 w-5 text-primary" aria-hidden="true" />
            {isWelcome ? t("firstRunNotice.title") : stepTitle}
          </DialogTitle>
          <DialogDescription>
            {isWelcome
              ? t("onboarding.intro")
              : t(`onboarding.steps.${progress.step}.description`)}
          </DialogDescription>
        </DialogHeader>

        <ol
          className="flex flex-wrap gap-1 px-6"
          aria-label={t("onboarding.progress", {
            current: index + 1,
            total: ONBOARDING_STEPS.length,
          })}
        >
          {ONBOARDING_STEPS.map((step, i) => (
            <li
              key={step}
              aria-current={i === index ? "step" : undefined}
              className={cn(
                "h-1.5 flex-1 rounded-full",
                i <= index ? "bg-primary" : "bg-muted",
              )}
            >
              <span className="sr-only">
                {t(`onboarding.steps.${step}.title`)}
              </span>
            </li>
          ))}
        </ol>

        <div className="max-h-[55vh] overflow-y-auto px-6 py-4">
          {progress.step === "welcome" && <WelcomeStep />}
          {progress.step === "detect" && (
            <DetectStep openSettings={openSettings} onClose={onClose} />
          )}
          {progress.step === "import" && <ImportStep />}
          {progress.step === "preset" && (
            <PresetStep
              progress={progress}
              onAdded={(id, name) =>
                setProgress((prev) => ({
                  ...prev,
                  addedProviderId: id,
                  addedProviderName: name,
                }))
              }
            />
          )}
          {progress.step === "proxy" && <ProxyStep />}
          {progress.step === "test" && <TestStep progress={progress} />}
          {progress.step === "done" && <DoneStep progress={progress} />}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border px-6 py-4">
          <div className="flex gap-2">
            {!isWelcome && !isDone && (
              <>
                <Button variant="ghost" onClick={() => onClose("later")}>
                  {t("onboarding.finishLater")}
                </Button>
                <Button variant="ghost" onClick={() => void finish("skip")}>
                  {t("onboarding.skipSetup")}
                </Button>
              </>
            )}
          </div>
          <div className="flex gap-2">
            {isWelcome ? (
              <>
                <Button variant="outline" onClick={() => void finish("skip")}>
                  {t("firstRunNotice.confirm")}
                </Button>
                <Button onClick={next}>{t("onboarding.start")}</Button>
              </>
            ) : isDone ? (
              <>
                <Button variant="outline" onClick={back}>
                  {t("onboarding.back")}
                </Button>
                <Button onClick={() => void finish("done")}>
                  {t("onboarding.finish")}
                </Button>
              </>
            ) : (
              <>
                <Button variant="outline" onClick={back}>
                  {t("onboarding.back")}
                </Button>
                <Button variant="outline" onClick={next}>
                  {t("onboarding.skipStep")}
                </Button>
                <Button onClick={next}>{t("onboarding.next")}</Button>
              </>
            )}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function WelcomeStep() {
  const { t } = useTranslation();
  return (
    <div className="space-y-3 text-sm leading-relaxed text-muted-foreground">
      <p className="whitespace-pre-line">{t("firstRunNotice.bodyDefault")}</p>
      <p className="whitespace-pre-line">{t("firstRunNotice.bodyOfficial")}</p>
      <p>{t("onboarding.welcomeOptional")}</p>
    </div>
  );
}

function DetectStep({
  openSettings,
  onClose,
}: {
  openSettings?: (tab: string) => void;
  onClose: (reason: OnboardingCloseReason) => void;
}) {
  const { t } = useTranslation();
  const { data, isFetching, isError, refetch } = useQuery({
    queryKey: queryKeys.onboarding.tools,
    queryFn: () => settingsApi.getToolVersions([...ONBOARDING_TOOLS]),
    staleTime: 60_000,
    retry: false,
  });
  const byName = new Map((data ?? []).map((tool) => [tool.name, tool]));

  return (
    <div className="space-y-3">
      <ul className="divide-y divide-border rounded-md border border-border">
        {ONBOARDING_TOOLS.map((name) => {
          const tool = byName.get(name);
          const installed = Boolean(tool?.version);
          return (
            <li
              key={name}
              className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
              data-tool={name}
            >
              <span className="flex items-center gap-2 font-medium">
                {isFetching && !tool ? (
                  <Loader2
                    className="h-4 w-4 animate-spin text-muted-foreground"
                    aria-hidden="true"
                  />
                ) : installed ? (
                  <CheckCircle2
                    className="h-4 w-4 text-emerald-600"
                    aria-hidden="true"
                  />
                ) : (
                  <CircleDashed
                    className="h-4 w-4 text-muted-foreground"
                    aria-hidden="true"
                  />
                )}
                {name}
              </span>
              <span className="text-muted-foreground">
                {isFetching && !tool
                  ? t("onboarding.detect.checking")
                  : installed
                    ? t("onboarding.detect.installed", {
                        version: tool?.version,
                      })
                    : t("onboarding.detect.notFound")}
              </span>
            </li>
          );
        })}
      </ul>
      {isError && (
        <p className="text-sm text-destructive" role="alert">
          {t("onboarding.detect.failed")}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          onClick={() => void refetch()}
          disabled={isFetching}
        >
          {t("onboarding.detect.recheck")}
        </Button>
        {openSettings && (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              onClose("later");
              openSettings("about");
            }}
          >
            {t("onboarding.detect.installHelp")}
          </Button>
        )}
      </div>
    </div>
  );
}

function ImportStep() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [outcomes, setOutcomes] = useState<
    Partial<Record<AppId, ImportOutcome>>
  >({});
  const importMutation = useAppMutation({
    mutationFn: async (app: AppId) => providersApi.importDefault(app),
    onSuccess: async (imported, app) => {
      setOutcomes((prev) => ({
        ...prev,
        [app]: imported ? "imported" : "nothing",
      }));
      await invalidateProviderScope(queryClient, app);
    },
    onError: (error, app) => {
      logError("[Onboarding] import failed", error);
      setOutcomes((prev) => ({ ...prev, [app]: "failed" }));
    },
  });

  return (
    <ul className="divide-y divide-border rounded-md border border-border">
      {IMPORTABLE_APPS.map((app) => {
        const outcome = outcomes[app];
        const pending =
          importMutation.isPending && importMutation.variables === app;
        return (
          <li
            key={app}
            className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
          >
            <span className="font-medium">{t(`apps.${app}`)}</span>
            <span className="flex items-center gap-3">
              {outcome && (
                <span
                  role="status"
                  className={cn(
                    "text-xs",
                    outcome === "failed"
                      ? "text-destructive"
                      : "text-muted-foreground",
                  )}
                >
                  {t(`onboarding.import.${outcome}`)}
                </span>
              )}
              <Button
                size="sm"
                variant="outline"
                disabled={pending}
                onClick={() => importMutation.mutate(app)}
                aria-label={t("onboarding.import.action", {
                  app: t(`apps.${app}`),
                })}
              >
                {pending && (
                  <Loader2 className="h-3 w-3 animate-spin" aria-hidden />
                )}
                {t("onboarding.import.button")}
              </Button>
            </span>
          </li>
        );
      })}
    </ul>
  );
}

function PresetStep({
  progress,
  onAdded,
}: {
  progress: OnboardingProgress;
  onAdded: (id: string, name: string) => void;
}) {
  const { t } = useTranslation();
  const presets = useMemo(keyOnlyPresets, []);
  const [presetIndex, setPresetIndex] = useState(0);
  const [apiKey, setApiKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const addMutation = useAddProviderMutation("claude");
  const presetId = useId();
  const keyId = useId();
  const preset = presets[presetIndex];
  const presetName = (p: (typeof presets)[number]) =>
    p.nameKey ? t(p.nameKey) : p.name;

  const add = async () => {
    if (!preset || !apiKey.trim()) return;
    setError(null);
    const config = JSON.parse(JSON.stringify(preset.settingsConfig)) as {
      env?: Record<string, unknown>;
    };
    config.env = {
      ...(config.env ?? {}),
      [preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN"]: apiKey.trim(),
    };
    try {
      const provider = await addMutation.mutateAsync({
        name: presetName(preset),
        settingsConfig: config as Record<string, unknown>,
        websiteUrl: preset.websiteUrl,
        category: preset.category,
        icon: preset.icon,
        iconColor: preset.iconColor,
      });
      setApiKey("");
      onAdded(provider.id, provider.name);
    } catch (e) {
      setError(extractErrorMessage(e) || t("onboarding.preset.failed"));
    }
  };

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <Label htmlFor={presetId}>{t("onboarding.preset.preset")}</Label>
        <select
          id={presetId}
          value={presetIndex}
          onChange={(e) => setPresetIndex(Number(e.target.value))}
          className="flex h-9 w-full rounded-md border border-border-default bg-background px-3 text-sm"
        >
          {presets.map((p, i) => (
            <option key={`${p.name}-${i}`} value={i}>
              {presetName(p)}
            </option>
          ))}
        </select>
        {preset?.apiKeyUrl && (
          <p className="text-xs text-muted-foreground">
            {t("onboarding.preset.keyHint", { url: preset.apiKeyUrl })}
          </p>
        )}
      </div>
      <div className="space-y-2">
        <Label htmlFor={keyId}>{t("onboarding.preset.apiKey")}</Label>
        <Input
          id={keyId}
          type="password"
          autoComplete="off"
          value={apiKey}
          onChange={(e) => setApiKey(e.target.value)}
        />
      </div>
      <Button
        onClick={() => void add()}
        disabled={!apiKey.trim() || addMutation.isPending}
      >
        {addMutation.isPending && (
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
        )}
        {t("onboarding.preset.add")}
      </Button>
      {error && (
        <p className="text-sm text-destructive" role="alert">
          {error}
        </p>
      )}
      {progress.addedProviderName && (
        <p
          className="text-sm text-emerald-700 dark:text-emerald-400"
          role="status"
        >
          {t("onboarding.preset.added", { name: progress.addedProviderName })}
        </p>
      )}
    </div>
  );
}

function ProxyStep() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const [started, setStarted] = useState<"idle" | "ok" | "failed">("idle");
  const enabled = settings?.enableLocalProxy ?? false;
  const switchId = useId();

  const toggle = useAppMutation({
    mutationFn: (value: boolean) =>
      settingsApi.patch({ enableLocalProxy: value }),
    onSettled: () =>
      queryClient.invalidateQueries({ queryKey: queryKeys.settings }),
  });
  const start = useAppMutation({
    mutationFn: () => proxyApi.startProxyServer(),
    onSuccess: async () => {
      setStarted("ok");
      await queryClient.invalidateQueries({ queryKey: queryKeys.proxy.status });
    },
    onError: () => setStarted("failed"),
  });

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4 rounded-md border border-border p-3">
        <Label htmlFor={switchId} className="text-sm">
          {t("onboarding.proxy.enable")}
        </Label>
        <Switch
          id={switchId}
          checked={enabled}
          disabled={toggle.isPending}
          onCheckedChange={(value) => toggle.mutate(value)}
        />
      </div>
      {enabled && (
        <div className="space-y-2">
          <Button
            variant="outline"
            size="sm"
            disabled={start.isPending}
            onClick={() => start.mutate()}
          >
            {t("onboarding.proxy.start")}
          </Button>
          {started !== "idle" && (
            <p
              role="status"
              className={cn(
                "text-sm",
                started === "failed"
                  ? "text-destructive"
                  : "text-muted-foreground",
              )}
            >
              {t(
                `onboarding.proxy.${started === "ok" ? "started" : "startFailed"}`,
              )}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

function TestStep({ progress }: { progress: OnboardingProgress }) {
  const { t } = useTranslation();
  const test = useAppMutation({
    mutationFn: () => streamCheckProvider("claude", progress.addedProviderId!),
  });

  if (!progress.addedProviderId) {
    return (
      <p className="text-sm text-muted-foreground">
        {t("onboarding.test.noProvider")}
      </p>
    );
  }

  const result = test.data;
  return (
    <div className="space-y-3">
      <Button onClick={() => test.mutate()} disabled={test.isPending}>
        {test.isPending && (
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
        )}
        {t("onboarding.test.run", { name: progress.addedProviderName })}
      </Button>
      <div role="status" className="text-sm">
        {result && (
          <p className="flex items-center gap-2">
            {result.success ? (
              <CheckCircle2 className="h-4 w-4 text-emerald-600" aria-hidden />
            ) : (
              <XCircle className="h-4 w-4 text-destructive" aria-hidden />
            )}
            {result.success
              ? t("onboarding.test.success", {
                  ms: result.responseTimeMs ?? "-",
                })
              : t("onboarding.test.failure", { message: result.message })}
          </p>
        )}
        {test.isError && (
          <p className="text-destructive">
            {t("onboarding.test.failure", {
              message: extractErrorMessage(test.error),
            })}
          </p>
        )}
      </div>
    </div>
  );
}

function DoneStep({ progress }: { progress: OnboardingProgress }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 text-sm text-muted-foreground">
      <p>{t("onboarding.done.summary")}</p>
      {progress.addedProviderName && (
        <p>
          {t("onboarding.preset.added", { name: progress.addedProviderName })}
        </p>
      )}
      <p>{t("onboarding.done.reopen")}</p>
    </div>
  );
}
