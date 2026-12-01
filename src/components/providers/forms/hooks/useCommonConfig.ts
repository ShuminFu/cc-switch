import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { configApi } from "@/lib/api";
import { logError } from "@/lib/log";
import { useOwnConfigWrite } from "./useOwnConfigWrite";

/**
 * One state machine for the per-app common-config snippet (CCS-1208): load
 * (with the one-time localStorage migration), default-on for new providers,
 * edit-mode inference, toggle, snippet edits, keeping the toggle in sync
 * with the config text, and extraction. The format lives in the adapter.
 */

export type MaybePromise<T> = T | Promise<T>;

export interface ApplyResult {
  updatedConfig: string;
  error?: string;
}

export interface ParsedSnippet<P> {
  value?: P;
  hasContent: boolean;
  error?: string;
}

export interface CommonConfigAdapter<P> {
  /** App key of the snippet in config.json. */
  storageKey: "claude" | "codex" | "gemini";
  /** Key of the pre-config.json snippet in localStorage. */
  legacyStorageKey: string;
  /** Name used in log messages. */
  label: string;
  defaultSnippet: string;
  /** i18n keys of the hook's messages. */
  messages: {
    saveFailed: string;
    extractFailed: string;
    extractNoCommonConfig: string;
    /** When set, toggling on an empty snippet shows this error. */
    noCommonConfigToApply?: string;
  };
  /**
   * The snippet editor commits every keystroke: the snippet state follows
   * the input even while it is invalid (Claude). Otherwise edits are
   * committed by a save button and an invalid snippet is rejected.
   */
  liveEdit?: boolean;
  parse(snippet: string, t: TFunction): ParsedSnippet<P>;
  /** Merges (`enabled`) or strips the snippet. */
  apply(
    config: string,
    snippet: string,
    parsed: P | undefined,
    enabled: boolean,
  ): MaybePromise<ApplyResult>;
  /** Whether the config text contains the snippet. */
  has(config: string, snippet: string, parsed: P | undefined): boolean;
  /** Whether an edited provider's stored config contains the snippet. */
  hasInitial(
    settingsConfig: Record<string, unknown>,
    snippet: string,
    parsed: P | undefined,
  ): boolean;
  /** `settingsConfig` sent to the backend's snippet extraction. */
  extractPayload(config: string): string;
  isEmptyExtract(extracted: string): boolean;
  /** Error for an extracted snippet that cannot be used. */
  validateExtracted?(extracted: string, t: TFunction): string | undefined;
}

export interface UseCommonConfigOptions {
  config: string;
  onConfigChange: (config: string) => void;
  initialData?: { settingsConfig?: Record<string, unknown> };
  initialEnabled?: boolean;
  selectedPresetId?: string;
  /** When false the hook does nothing and reports a disabled state. */
  enabled?: boolean;
}

const isPromise = <T>(value: MaybePromise<T>): value is Promise<T> =>
  typeof (value as Promise<T> | undefined)?.then === "function";

export function useCommonConfig<P>(
  adapter: CommonConfigAdapter<P>,
  {
    config,
    onConfigChange,
    initialData,
    initialEnabled,
    selectedPresetId,
    enabled = true,
  }: UseCommonConfigOptions,
) {
  const { t } = useTranslation();
  const [useCommonConfig, setUseCommonConfig] = useState(false);
  const [commonConfigSnippet, setSnippet] = useState(adapter.defaultSnippet);
  const [commonConfigError, setCommonConfigError] = useState("");
  const [isLoading, setIsLoading] = useState(true);
  const [isExtracting, setIsExtracting] = useState(false);
  const { markOwnWrite, isOwnWrite } = useOwnConfigWrite();
  const initializedNew = useRef(false);
  const initializedEdit = useRef(false);

  // An async merge can finish out of order. Each write takes a sequence
  // number; a result lands only if it is still the latest operation and
  // the config it started from was not edited meanwhile.
  const opSeq = useRef(0);
  const latestConfig = useRef(config);
  useEffect(() => {
    latestConfig.current = config;
  }, [config]);
  const isStale = useCallback(
    (seq: number, base: string) =>
      seq !== opSeq.current || base !== latestConfig.current,
    [],
  );

  /** Runs `next` on an apply result; async results are dropped when stale. */
  const after = useCallback(
    <R>(
      result: MaybePromise<ApplyResult>,
      seq: number,
      base: string,
      next: (r: ApplyResult) => MaybePromise<R>,
      stale: R,
    ): MaybePromise<R> =>
      isPromise(result)
        ? result
            .catch((e: unknown) => ({ updatedConfig: base, error: String(e) }))
            .then((r) => (isStale(seq, base) ? stale : next(r)))
        : next(result),
    [isStale],
  );

  const save = useCallback(
    (value: string) =>
      configApi
        .setCommonConfigSnippet(adapter.storageKey, value)
        .catch((error: unknown) => {
          logError(`Failed to save ${adapter.label} common config:`, error);
          setCommonConfigError(
            t(adapter.messages.saveFailed, { error: String(error) }),
          );
        }),
    [adapter, t],
  );

  useEffect(() => {
    if (!enabled) return;
    initializedNew.current = false;
    initializedEdit.current = false;
  }, [selectedPresetId, enabled, initialEnabled]);

  // Load from config.json, migrating a localStorage snippet once.
  useEffect(() => {
    if (!enabled) {
      setIsLoading(false);
      return;
    }
    let mounted = true;
    const load = async () => {
      try {
        const snippet = await configApi.getCommonConfigSnippet(
          adapter.storageKey,
        );
        if (snippet && snippet.trim()) {
          if (mounted) setSnippet(snippet);
          return;
        }
        if (typeof window === "undefined") return;
        try {
          const legacy = window.localStorage.getItem(adapter.legacyStorageKey);
          if (!legacy || !legacy.trim()) return;
          if (adapter.parse(legacy, t).error) {
            console.warn(
              `[migration] Legacy ${adapter.label} common config snippet has an unsupported format; skipping migration`,
            );
            return;
          }
          await configApi.setCommonConfigSnippet(adapter.storageKey, legacy);
          if (mounted) setSnippet(legacy);
          window.localStorage.removeItem(adapter.legacyStorageKey);
          console.log(
            `[migration] ${adapter.label} common config moved from localStorage to config.json`,
          );
        } catch (e) {
          console.warn("[migration] Failed to migrate from localStorage:", e);
        }
      } catch (error) {
        logError(`Failed to load ${adapter.label} common config:`, error);
      } finally {
        if (mounted) setIsLoading(false);
      }
    };
    void load();
    return () => {
      mounted = false;
    };
    // The adapter is stable per hook instance; `t` only formats warnings.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled]);

  /** Merges the snippet on init; returns the effect cleanup. */
  const mergeOnInit = useCallback(
    (parsed: ParsedSnippet<P>) => {
      let cancelled = false;
      const seq = ++opSeq.current;
      const base = config;
      void after(
        adapter.apply(base, commonConfigSnippet, parsed.value, true),
        seq,
        base,
        ({ updatedConfig, error }) => {
          if (cancelled) return;
          if (error) {
            setCommonConfigError(error);
            setUseCommonConfig(false);
            return;
          }
          setCommonConfigError("");
          setUseCommonConfig(true);
          markOwnWrite(base, updatedConfig);
          onConfigChange(updatedConfig);
        },
        undefined,
      );
      return () => {
        cancelled = true;
      };
    },
    [adapter, after, commonConfigSnippet, config, markOwnWrite, onConfigChange],
  );

  /** Parses the snippet for init; shows a parse error of a non-empty one. */
  const parseForInit = useCallback(() => {
    const parsed = adapter.parse(commonConfigSnippet, t);
    if (parsed.error) {
      if (commonConfigSnippet.trim()) setCommonConfigError(parsed.error);
      setUseCommonConfig(false);
      return null;
    }
    return parsed;
  }, [adapter, commonConfigSnippet, t]);

  // Edit mode: explicit flag first, else inferred from the stored config.
  useEffect(() => {
    if (!enabled || isLoading || initializedEdit.current) return;
    if (!initialData?.settingsConfig) return;
    initializedEdit.current = true;
    const parsed = parseForInit();
    if (!parsed) return;
    const inferred = adapter.hasInitial(
      initialData.settingsConfig,
      commonConfigSnippet,
      parsed.value,
    );
    const hasCommon = initialEnabled ?? inferred;
    if (hasCommon && !inferred && parsed.hasContent) return mergeOnInit(parsed);
    setCommonConfigError("");
    setUseCommonConfig(hasCommon);
  }, [
    adapter,
    commonConfigSnippet,
    enabled,
    initialData,
    initialEnabled,
    isLoading,
    mergeOnInit,
    parseForInit,
  ]);

  // New provider: a non-empty valid snippet is on by default.
  useEffect(() => {
    if (!enabled || initialData || isLoading || initializedNew.current) return;
    initializedNew.current = true;
    const parsed = parseForInit();
    if (!parsed || !parsed.hasContent) return;
    return mergeOnInit(parsed);
  }, [enabled, initialData, isLoading, mergeOnInit, parseForInit]);

  const handleCommonConfigToggle = useCallback(
    (checked: boolean): MaybePromise<void> => {
      // Taken before the sync checks so an older in-flight result is void.
      const seq = ++opSeq.current;
      const base = config;
      const parsed = adapter.parse(commonConfigSnippet, t);
      const emptyError =
        !parsed.hasContent && adapter.messages.noCommonConfigToApply;
      if (parsed.error || emptyError) {
        setCommonConfigError(parsed.error || t(emptyError as string));
        setUseCommonConfig(false);
        return;
      }
      return after(
        adapter.apply(base, commonConfigSnippet, parsed.value, checked),
        seq,
        base,
        ({ updatedConfig, error }) => {
          if (error) {
            setCommonConfigError(error);
            setUseCommonConfig(false);
            return;
          }
          setCommonConfigError("");
          setUseCommonConfig(checked);
          markOwnWrite(base, updatedConfig);
          onConfigChange(updatedConfig);
        },
        undefined,
      );
    },
    [
      adapter,
      after,
      commonConfigSnippet,
      config,
      markOwnWrite,
      onConfigChange,
      t,
    ],
  );

  const handleCommonConfigSnippetChange = useCallback(
    (value: string): MaybePromise<boolean> => {
      const seq = ++opSeq.current;
      const base = config;
      const previous = commonConfigSnippet;
      const prevParsed = adapter.parse(previous, t);
      const prevActive = !prevParsed.error && prevParsed.hasContent;
      if (adapter.liveEdit) setSnippet(value);
      const stored = value.trim() ? value : "";
      const commit = () => {
        setCommonConfigError("");
        if (!adapter.liveEdit) setSnippet(stored);
        void save(stored);
        return true;
      };
      const fail = (error: string) => {
        setCommonConfigError(error);
        return false;
      };
      const strip = (next: (r: ApplyResult) => MaybePromise<boolean>) =>
        prevActive
          ? after(
              adapter.apply(base, previous, prevParsed.value, false),
              seq,
              base,
              (r) => (r.error ? fail(r.error) : next(r)),
              false,
            )
          : next({ updatedConfig: base });

      if (!value.trim()) {
        setCommonConfigError("");
        if (!useCommonConfig) return commit();
        return strip(({ updatedConfig }) => {
          onConfigChange(updatedConfig);
          setUseCommonConfig(false);
          return commit();
        });
      }

      const parsed = adapter.parse(value, t);
      if (parsed.error) return fail(parsed.error);
      if (!useCommonConfig) return commit();
      return strip(({ updatedConfig }) =>
        after(
          adapter.apply(updatedConfig, value, parsed.value, true),
          seq,
          base,
          (added) => {
            if (added.error) return fail(added.error);
            markOwnWrite(base, added.updatedConfig);
            onConfigChange(added.updatedConfig);
            return commit();
          },
          false,
        ),
      );
    },
    [
      adapter,
      after,
      commonConfigSnippet,
      config,
      markOwnWrite,
      onConfigChange,
      save,
      t,
      useCommonConfig,
    ],
  );

  // Keep the toggle in sync with config edits that did not come from here.
  useEffect(() => {
    if (!enabled) return;
    if (isOwnWrite(config) || isLoading) return;
    const parsed = adapter.parse(commonConfigSnippet, t);
    setUseCommonConfig(
      !parsed.error && adapter.has(config, commonConfigSnippet, parsed.value),
    );
  }, [adapter, commonConfigSnippet, config, enabled, isLoading, isOwnWrite, t]);

  const handleExtract = useCallback(async () => {
    setIsExtracting(true);
    setCommonConfigError("");
    try {
      const extracted = await configApi.extractCommonConfigSnippet(
        adapter.storageKey,
        { settingsConfig: adapter.extractPayload(config) },
      );
      if (!extracted || adapter.isEmptyExtract(extracted)) {
        setCommonConfigError(t(adapter.messages.extractNoCommonConfig));
        return;
      }
      const invalid = adapter.validateExtracted?.(extracted, t);
      if (invalid) {
        setCommonConfigError(invalid);
        return;
      }
      setSnippet(extracted);
      await configApi.setCommonConfigSnippet(adapter.storageKey, extracted);
    } catch (error) {
      logError(`Failed to extract ${adapter.label} common config:`, error);
      setCommonConfigError(
        t(adapter.messages.extractFailed, { error: String(error) }),
      );
    } finally {
      setIsExtracting(false);
    }
  }, [adapter, config, t]);

  const clearCommonConfigError = useCallback(
    () => setCommonConfigError(""),
    [],
  );

  return {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    isLoading,
    isExtracting,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
    handleExtract,
    clearCommonConfigError,
  };
}
