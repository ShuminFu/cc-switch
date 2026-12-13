import { useState, useEffect, useCallback, useMemo, useRef } from "react";
import type {
  ProviderPreset,
  TemplateValueConfig,
} from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import { applyTemplateValues } from "@/utils/providerConfigUtils";
import { deepClone } from "@/utils/deepClone";

type TemplatePath = Array<string | number>;
type TemplateValueMap = Record<string, TemplateValueConfig>;

interface PresetEntry {
  id: string;
  preset: ProviderPreset | CodexProviderPreset;
}

interface UseTemplateValuesProps {
  selectedPresetId: string | null;
  presetEntries: PresetEntry[];
  settingsConfig: string;
  onConfigChange: (config: string) => void;
  /** Reads the latest settingsConfig at call time (see useApiKeyState). */
  getSettingsConfig?: () => string;
}

/**
 * 收集配置中包含模板占位符的路径
 */
const collectTemplatePaths = (
  source: unknown,
  templateKeys: string[],
  currentPath: TemplatePath = [],
  acc: TemplatePath[] = [],
): TemplatePath[] => {
  if (typeof source === "string") {
    const hasPlaceholder = templateKeys.some((key) =>
      source.includes(`\${${key}}`),
    );
    if (hasPlaceholder) {
      acc.push([...currentPath]);
    }
    return acc;
  }

  if (Array.isArray(source)) {
    source.forEach((item, index) =>
      collectTemplatePaths(item, templateKeys, [...currentPath, index], acc),
    );
    return acc;
  }

  if (source && typeof source === "object") {
    Object.entries(source).forEach(([key, value]) =>
      collectTemplatePaths(value, templateKeys, [...currentPath, key], acc),
    );
  }

  return acc;
};

/**
 * 根据路径获取值
 */
const getValueAtPath = (source: any, path: TemplatePath) => {
  return path.reduce<any>((acc, key) => {
    if (acc === undefined || acc === null) {
      return undefined;
    }
    return acc[key as keyof typeof acc];
  }, source);
};

/**
 * 根据路径设置值
 */
const setValueAtPath = (
  target: any,
  path: TemplatePath,
  value: unknown,
): any => {
  if (path.length === 0) {
    return value;
  }

  let current = target;

  for (let i = 0; i < path.length - 1; i++) {
    const key = path[i];
    const nextKey = path[i + 1];
    const isNextIndex = typeof nextKey === "number";

    if (current[key as keyof typeof current] === undefined) {
      current[key as keyof typeof current] = isNextIndex ? [] : {};
    } else {
      const currentValue = current[key as keyof typeof current];
      if (isNextIndex && !Array.isArray(currentValue)) {
        current[key as keyof typeof current] = [];
      } else if (
        !isNextIndex &&
        (typeof currentValue !== "object" || currentValue === null)
      ) {
        current[key as keyof typeof current] = {};
      }
    }

    current = current[key as keyof typeof current];
  }

  const finalKey = path[path.length - 1];
  current[finalKey as keyof typeof current] = value;
  return target;
};

/**
 * 应用模板值到配置字符串（只更新模板占位符所在的字段）
 *
 * Returns `{ ok: false }` when the current config text is not valid JSON so
 * the caller can leave the editor untouched instead of replacing the whole
 * config with the preset.
 */
export const applyTemplateValuesToConfigString = (
  presetConfig: any,
  currentConfigString: string,
  values: TemplateValueMap,
): { ok: true; config: string } | { ok: false } => {
  let parsedConfig: unknown;
  try {
    parsedConfig = currentConfigString.trim()
      ? JSON.parse(currentConfigString)
      : {};
  } catch {
    return { ok: false };
  }

  const replacedConfig = applyTemplateValues(presetConfig, values);
  const templateKeys = Object.keys(values);
  if (templateKeys.length === 0) {
    return { ok: true, config: JSON.stringify(replacedConfig, null, 2) };
  }

  const placeholderPaths = collectTemplatePaths(presetConfig, templateKeys);

  let targetConfig: any;
  if (Array.isArray(parsedConfig)) {
    targetConfig = [...parsedConfig];
  } else if (parsedConfig && typeof parsedConfig === "object") {
    targetConfig = deepClone(parsedConfig);
  } else {
    targetConfig = {};
  }

  if (placeholderPaths.length === 0) {
    return { ok: true, config: JSON.stringify(targetConfig, null, 2) };
  }

  let mutatedConfig = targetConfig;

  for (const path of placeholderPaths) {
    const nextValue = getValueAtPath(replacedConfig, path);
    if (path.length === 0) {
      mutatedConfig = nextValue;
    } else {
      setValueAtPath(mutatedConfig, path, nextValue);
    }
  }

  return { ok: true, config: JSON.stringify(mutatedConfig, null, 2) };
};

/**
 * 管理模板变量的状态和逻辑
 */
export function useTemplateValues({
  selectedPresetId,
  presetEntries,
  settingsConfig,
  onConfigChange,
  getSettingsConfig,
}: UseTemplateValuesProps) {
  const [templateValues, setTemplateValuesState] = useState<TemplateValueMap>(
    {},
  );
  // Mirror of templateValues so handlers compute the next map without doing
  // side effects inside a state updater.
  const templateValuesRef = useRef<TemplateValueMap>({});
  const setTemplateValues = useCallback((next: TemplateValueMap) => {
    templateValuesRef.current = next;
    setTemplateValuesState(next);
  }, []);
  // Set when a template edit could not be applied because the config JSON is
  // currently invalid; the editor text is left unchanged in that case.
  const [templateConfigError, setTemplateConfigError] = useState(false);

  // 获取当前选中的预设
  const selectedPreset = useMemo(() => {
    if (!selectedPresetId || selectedPresetId === "custom") {
      return null;
    }
    const entry = presetEntries.find((item) => item.id === selectedPresetId);
    // 只处理 ProviderPreset (Claude 预设)
    if (entry && "settingsConfig" in entry.preset) {
      return entry.preset as ProviderPreset;
    }
    return null;
  }, [selectedPresetId, presetEntries]);

  // 获取模板变量条目
  const templateValueEntries = useMemo(() => {
    if (!selectedPreset?.templateValues) {
      return [];
    }
    return Object.entries(selectedPreset.templateValues) as Array<
      [string, TemplateValueConfig]
    >;
  }, [selectedPreset]);

  // 当选择预设时，初始化模板值
  useEffect(() => {
    if (selectedPreset?.templateValues) {
      const initialValues = Object.fromEntries(
        Object.entries(selectedPreset.templateValues).map(([key, config]) => [
          key,
          {
            ...config,
            editorValue: config.editorValue || config.defaultValue || "",
          },
        ]),
      );
      setTemplateValues(initialValues);
    } else {
      setTemplateValues({});
    }
    setTemplateConfigError(false);
  }, [selectedPreset, setTemplateValues]);

  // 处理模板值变化
  const handleTemplateValueChange = useCallback(
    (key: string, value: string) => {
      if (!selectedPreset?.templateValues) {
        return;
      }

      const config = selectedPreset.templateValues[key];
      if (!config) {
        return;
      }

      const prev = templateValuesRef.current;
      const prevEntry = prev[key];
      const nextEntry: TemplateValueConfig = {
        ...config,
        ...(prevEntry ?? {}),
        editorValue: value,
      };
      const nextValues: TemplateValueMap = {
        ...prev,
        [key]: nextEntry,
      };
      setTemplateValues(nextValues);

      // 应用模板值到配置（读取最新的编辑器内容；JSON 无效时不覆盖编辑器）
      const currentConfig = getSettingsConfig
        ? getSettingsConfig()
        : settingsConfig;
      try {
        const result = applyTemplateValuesToConfigString(
          selectedPreset.settingsConfig,
          currentConfig,
          nextValues,
        );
        if (result.ok) {
          setTemplateConfigError(false);
          onConfigChange(result.config);
        } else {
          setTemplateConfigError(true);
        }
      } catch (err) {
        console.error("更新模板值失败:", err);
      }
    },
    [
      selectedPreset,
      settingsConfig,
      getSettingsConfig,
      onConfigChange,
      setTemplateValues,
    ],
  );

  // 验证所有模板值是否已填写
  const validateTemplateValues = useCallback((): {
    isValid: boolean;
    missingField?: { key: string; label: string };
  } => {
    if (templateValueEntries.length === 0) {
      return { isValid: true };
    }

    for (const [key, config] of templateValueEntries) {
      const entry = templateValues[key];
      const resolvedValue = (
        entry?.editorValue ??
        entry?.defaultValue ??
        config.defaultValue ??
        ""
      ).trim();
      if (!resolvedValue) {
        return {
          isValid: false,
          missingField: { key, label: config.label },
        };
      }
    }

    return { isValid: true };
  }, [templateValueEntries, templateValues]);

  return {
    templateValues,
    templateValueEntries,
    selectedPreset,
    templateConfigError,
    handleTemplateValueChange,
    validateTemplateValues,
  };
}
