import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { CheckCircle2, Circle } from "lucide-react";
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
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ThemeSettings } from "@/components/settings/ThemeSettings";
import { useSettingsQuery } from "@/lib/query";
import {
  providersApi,
  secureStorageApi,
  settingsApi,
  uxApi,
  type AppId,
  type DetectedCli,
  type ImportCandidate,
} from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Window event that (re)opens the wizard, e.g. from Settings (UX-02). */
export const OPEN_ONBOARDING_EVENT = "cc-switch:open-onboarding";

export function openOnboarding() {
  window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT));
}

const STEPS = ["welcome", "clis", "import", "security"] as const;
const NO_CANDIDATES: ImportCandidate[] = [];
const NO_CLIS: DetectedCli[] = [];
type Step = (typeof STEPS)[number];

const LANGUAGES = [
  ["en", "settings.languageOptionEnglish"],
  ["zh", "settings.languageOptionChinese"],
  ["zh-TW", "settings.languageOptionTraditionalChinese"],
  ["ja", "settings.languageOptionJapanese"],
  ["de", "settings.languageOptionGerman"],
] as const;

/**
 * First-run wizard (UX-02): language/theme, CLI detection, import of
 * providers from env vars / .env files (TS-08), keychain. Opens on a fresh
 * install, can be skipped at any step, and is re-runnable from Settings.
 * Everything it calls is local, so it works offline.
 */
export function OnboardingWizard() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const [manualOpen, setManualOpen] = useState(false);
  const [step, setStep] = useState<Step>("welcome");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [envFile, setEnvFile] = useState("");
  const [extraFiles, setExtraFiles] = useState<string[]>([]);
  const [importing, setImporting] = useState(false);

  const firstRun =
    settings != null && settings.firstRunNoticeConfirmed !== true;
  const open = firstRun || manualOpen;

  useEffect(() => {
    const handler = () => {
      setStep("welcome");
      setManualOpen(true);
    };
    window.addEventListener(OPEN_ONBOARDING_EVENT, handler);
    return () => window.removeEventListener(OPEN_ONBOARDING_EVENT, handler);
  }, []);

  const { data: clis = NO_CLIS } = useQuery({
    queryKey: ["onboarding", "clis"],
    queryFn: () => uxApi.detectInstalledClis(),
    enabled: open && step === "clis",
  });
  const { data: candidates = NO_CANDIDATES, refetch: rescan } = useQuery({
    queryKey: ["onboarding", "candidates", extraFiles],
    queryFn: () => uxApi.scanImportCandidates(extraFiles),
    enabled: open && step === "import",
  });
  const { data: secure, refetch: refetchSecure } = useQuery({
    queryKey: ["secureStorageStatus"],
    queryFn: () => secureStorageApi.status(),
    enabled: open && step === "security",
  });

  // Pre-select new (non-duplicate) candidates.
  useEffect(() => {
    setSelected(
      new Set(candidates.filter((c) => !c.duplicateOf).map((c) => c.key)),
    );
  }, [candidates]);

  const finish = async () => {
    setManualOpen(false);
    if (!settings) return;
    try {
      const { webdavSync: _webdav, ...rest } = settings;
      await settingsApi.save({
        ...rest,
        language: i18n.language as typeof settings.language,
        firstRunNoticeConfirmed: true,
      });
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
    } catch (error) {
      console.error("[Onboarding] failed to save settings", error);
    }
  };

  const changeLanguage = (lang: string) => {
    void i18n.changeLanguage(lang);
    try {
      localStorage.setItem("language", lang);
    } catch {
      // Not persisted; settings are saved when the wizard finishes.
    }
  };

  const importSelected = async () => {
    setImporting(true);
    try {
      const result = await uxApi.applyImportCandidates(
        [...selected],
        extraFiles,
      );
      await queryClient.invalidateQueries({ queryKey: ["providers"] });
      await providersApi.updateTrayMenu().catch(() => undefined);
      toast.success(
        t("ux.onboarding.imported", { count: result.created.length }),
      );
      await rescan();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setImporting(false);
    }
  };

  const importLive = async (app: string) => {
    try {
      const imported = await providersApi.importDefault(app as AppId);
      await queryClient.invalidateQueries({ queryKey: ["providers", app] });
      await queryClient.invalidateQueries({ queryKey: ["onboarding", "clis"] });
      toast.success(
        imported
          ? t("ux.onboarding.liveImported", { app: t(`apps.${app}`) })
          : t("ux.onboarding.nothingToImport"),
      );
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const index = STEPS.indexOf(step);
  const describe = (c: ImportCandidate) =>
    [c.baseUrl ?? t("ux.onboarding.defaultEndpoint"), c.apiKeyMasked, c.model]
      .filter(Boolean)
      .join(" · ");

  return (
    <Dialog open={open} onOpenChange={(next) => !next && void finish()}>
      <DialogContent className="max-w-2xl" zIndex="top">
        <DialogHeader>
          <DialogTitle>{t(`ux.onboarding.${step}.title`)}</DialogTitle>
          <DialogDescription>
            {t("ux.onboarding.stepOf", {
              current: index + 1,
              total: STEPS.length,
            })}
          </DialogDescription>
        </DialogHeader>

        <div className="max-h-[60vh] space-y-4 overflow-y-auto px-6 py-4 text-sm">
          {step === "welcome" && (
            <>
              <p className="whitespace-pre-line leading-relaxed">
                {t("firstRunNotice.bodyDefault")}
              </p>
              <p className="whitespace-pre-line leading-relaxed text-muted-foreground">
                {t("firstRunNotice.bodyOfficial")}
              </p>
              <fieldset className="space-y-2">
                <legend className="font-medium">
                  {t("settings.language")}
                </legend>
                <div className="flex flex-wrap gap-2">
                  {LANGUAGES.map(([lang, key]) => (
                    <Button
                      key={lang}
                      size="sm"
                      variant={i18n.language === lang ? "default" : "outline"}
                      aria-pressed={i18n.language === lang}
                      onClick={() => changeLanguage(lang)}
                    >
                      {t(key)}
                    </Button>
                  ))}
                </div>
              </fieldset>
              <ThemeSettings />
            </>
          )}

          {step === "clis" && (
            <>
              <p>{t("ux.onboarding.clis.description")}</p>
              <ul className="space-y-2">
                {clis.map((cli) => {
                  const found = Boolean(cli.binaryPath) || cli.configDirExists;
                  return (
                    <li
                      key={cli.app}
                      className="flex items-center gap-3 rounded-lg border border-border px-3 py-2"
                    >
                      {found ? (
                        <CheckCircle2
                          className="h-4 w-4 text-emerald-500"
                          aria-hidden="true"
                        />
                      ) : (
                        <Circle
                          className="h-4 w-4 text-muted-foreground"
                          aria-hidden="true"
                        />
                      )}
                      <div className="min-w-0 flex-1">
                        <p className="font-medium">{t(`apps.${cli.app}`)}</p>
                        <p className="truncate text-xs text-muted-foreground">
                          {cli.binaryPath
                            ? t("ux.onboarding.clis.installed", {
                                path: cli.binaryPath,
                              })
                            : cli.configDirExists
                              ? t("ux.onboarding.clis.configOnly")
                              : t("ux.onboarding.clis.notFound")}
                          {" · "}
                          {t("ux.onboarding.clis.providers", {
                            count: cli.providerCount,
                          })}
                        </p>
                      </div>
                      {cli.configDirExists && cli.providerCount === 0 && (
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => void importLive(cli.app)}
                        >
                          {t("ux.onboarding.clis.importLive")}
                        </Button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </>
          )}

          {step === "import" && (
            <>
              <p>{t("ux.onboarding.import.description")}</p>
              {candidates.length === 0 ? (
                <p className="text-muted-foreground">
                  {t("ux.onboarding.import.none")}
                </p>
              ) : (
                <ul className="space-y-2">
                  {candidates.map((c) => {
                    const id = `ux-import-${c.key}`;
                    return (
                      <li
                        key={c.key}
                        className="flex items-start gap-3 rounded-lg border border-border px-3 py-2"
                      >
                        <Checkbox
                          id={id}
                          checked={selected.has(c.key)}
                          disabled={Boolean(c.duplicateOf)}
                          onCheckedChange={(v) =>
                            setSelected((prev) => {
                              const next = new Set(prev);
                              if (v === true) next.add(c.key);
                              else next.delete(c.key);
                              return next;
                            })
                          }
                        />
                        <Label htmlFor={id} className="min-w-0 flex-1">
                          <span className="block font-medium">
                            {c.name} — {t(`apps.${c.app}`)}
                          </span>
                          <span className="block truncate text-xs text-muted-foreground">
                            {describe(c)}
                          </span>
                          <span className="block text-xs text-muted-foreground">
                            {c.duplicateOf
                              ? t("ux.onboarding.import.duplicate", {
                                  id: c.duplicateOf,
                                })
                              : t("ux.onboarding.import.source", {
                                  source: c.source,
                                })}
                          </span>
                        </Label>
                      </li>
                    );
                  })}
                </ul>
              )}
              <form
                className="flex items-end gap-2"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (envFile.trim()) {
                    setExtraFiles((prev) => [...prev, envFile.trim()]);
                    setEnvFile("");
                  }
                }}
              >
                <div className="flex-1 space-y-1">
                  <Label htmlFor="ux-env-file">
                    {t("ux.onboarding.import.envFile")}
                  </Label>
                  <Input
                    id="ux-env-file"
                    value={envFile}
                    onChange={(event) => setEnvFile(event.target.value)}
                    placeholder="/path/to/project/.env"
                  />
                </div>
                <Button type="submit" variant="outline">
                  {t("ux.onboarding.import.scan")}
                </Button>
              </form>
              <p className="text-xs text-muted-foreground">
                {t("ux.onboarding.import.keychainNote")}
              </p>
            </>
          )}

          {step === "security" && (
            <>
              <div className="flex items-center justify-between gap-4 rounded-lg border border-border px-3 py-2">
                <div>
                  <Label htmlFor="ux-keychain" className="font-medium">
                    {t("ux.onboarding.security.keychain")}
                  </Label>
                  <p className="text-xs text-muted-foreground">
                    {secure?.available === false
                      ? (secure.reason ??
                        t("ux.onboarding.security.unavailable"))
                      : t("ux.onboarding.security.keychainHint")}
                  </p>
                </div>
                <Switch
                  id="ux-keychain"
                  checked={secure?.enabled ?? false}
                  disabled={!secure?.available}
                  onCheckedChange={(enabled) =>
                    void secureStorageApi
                      .setEnabled(enabled)
                      .then(() => refetchSecure())
                      .catch((error) => toast.error(extractErrorMessage(error)))
                  }
                />
              </div>
              <p className="text-muted-foreground">
                {t("ux.onboarding.security.syncHint")}
              </p>
            </>
          )}
        </div>

        <DialogFooter className="flex items-center justify-between gap-2 sm:justify-between">
          <Button variant="ghost" onClick={() => void finish()}>
            {t("ux.onboarding.skip")}
          </Button>
          <div className="flex gap-2">
            {index > 0 && (
              <Button
                variant="outline"
                onClick={() => setStep(STEPS[index - 1])}
              >
                {t("common.back")}
              </Button>
            )}
            {step === "import" && candidates.length > 0 && (
              <Button
                variant="outline"
                disabled={selected.size === 0 || importing}
                onClick={() => void importSelected()}
              >
                {t("ux.onboarding.import.importSelected", {
                  count: selected.size,
                })}
              </Button>
            )}
            {index < STEPS.length - 1 ? (
              <Button onClick={() => setStep(STEPS[index + 1])}>
                {t("common.next")}
              </Button>
            ) : (
              <Button onClick={() => void finish()}>{t("common.done")}</Button>
            )}
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
