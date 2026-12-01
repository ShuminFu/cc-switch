import { useCallback } from "react";
import { codexCommonConfigAdapter } from "./commonConfigAdapters";
import { useCommonConfig } from "./useCommonConfig";

interface UseCodexCommonConfigProps {
  codexConfig: string;
  onConfigChange: (config: string) => void;
  initialData?: {
    settingsConfig?: Record<string, unknown>;
  };
  initialEnabled?: boolean;
  selectedPresetId?: string;
}

/**
 * Codex common config snippet (TOML), stored in config.json and merged by
 * the backend so comments and key order survive (CCS-1208 adapter).
 */
export function useCodexCommonConfig({
  codexConfig,
  ...options
}: UseCodexCommonConfigProps) {
  const state = useCommonConfig(codexCommonConfigAdapter, {
    config: codexConfig,
    ...options,
  });
  const { handleCommonConfigToggle: toggle } = state;
  const { handleCommonConfigSnippetChange: change } = state;

  // The TOML merge is asynchronous: callers always get a promise.
  const handleCommonConfigToggle = useCallback(
    async (checked: boolean): Promise<void> => {
      await toggle(checked);
    },
    [toggle],
  );
  const handleCommonConfigSnippetChange = useCallback(
    async (value: string): Promise<boolean> => change(value),
    [change],
  );

  return {
    ...state,
    handleCommonConfigToggle,
    handleCommonConfigSnippetChange,
  };
}
