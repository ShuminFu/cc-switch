import { useMemo } from "react";
import { geminiCommonConfigAdapter } from "./commonConfigAdapters";
import { useCommonConfig } from "./useCommonConfig";

interface UseGeminiCommonConfigProps {
  envValue: string;
  onEnvChange: (env: string) => void;
  envStringToObj: (envString: string) => Record<string, string>;
  envObjToString: (envObj: Record<string, unknown>) => string;
  initialData?: {
    settingsConfig?: Record<string, unknown>;
  };
  initialEnabled?: boolean;
  selectedPresetId?: string;
}

/**
 * Gemini common config snippet (a JSON object of env pairs), written to
 * Gemini's `.env` except GOOGLE_GEMINI_BASE_URL and GEMINI_API_KEY
 * (CCS-1208 adapter).
 */
export function useGeminiCommonConfig({
  envValue,
  onEnvChange,
  envStringToObj,
  envObjToString,
  ...options
}: UseGeminiCommonConfigProps) {
  const adapter = useMemo(
    () => geminiCommonConfigAdapter(envStringToObj, envObjToString),
    [envStringToObj, envObjToString],
  );
  const state = useCommonConfig(adapter, {
    config: envValue,
    onConfigChange: onEnvChange,
    ...options,
  });
  // The env adapter is synchronous.
  return {
    ...state,
    handleCommonConfigToggle: state.handleCommonConfigToggle as (
      checked: boolean,
    ) => void,
    handleCommonConfigSnippetChange: state.handleCommonConfigSnippetChange as (
      value: string,
    ) => boolean,
  };
}
