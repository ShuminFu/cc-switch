import { claudeCommonConfigAdapter } from "./commonConfigAdapters";
import { useCommonConfig } from "./useCommonConfig";

interface UseCommonConfigSnippetProps {
  settingsConfig: string;
  onConfigChange: (config: string) => void;
  initialData?: {
    settingsConfig?: Record<string, unknown>;
  };
  initialEnabled?: boolean;
  selectedPresetId?: string;
  /** When false, the hook skips all logic and returns disabled state. Default: true */
  enabled?: boolean;
}

/**
 * Claude common config snippet (JSON), stored in config.json and
 * deep-merged into the provider's settings (CCS-1208 adapter).
 */
export function useCommonConfigSnippet({
  settingsConfig,
  ...options
}: UseCommonConfigSnippetProps) {
  const state = useCommonConfig(claudeCommonConfigAdapter, {
    config: settingsConfig,
    ...options,
  });
  // The JSON adapter is synchronous; the editor commits every keystroke.
  return {
    ...state,
    handleCommonConfigToggle: state.handleCommonConfigToggle as (
      checked: boolean,
    ) => void,
    handleCommonConfigSnippetChange: state.handleCommonConfigSnippetChange as (
      value: string,
    ) => void,
  };
}
