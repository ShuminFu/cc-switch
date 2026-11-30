/**
 * JSON settingsConfig: common-config snippet merge / removal / detection.
 */
import { deepClone } from "@/utils/deepClone";
import i18next from "i18next";
import { isPlainObject } from "@/utils/objectPath";

export const deepMerge = (
  target: Record<string, unknown>,
  source: Record<string, unknown>,
): Record<string, unknown> => {
  Object.entries(source).forEach(([key, value]) => {
    if (isPlainObject(value)) {
      let next = target[key];
      if (!isPlainObject(next)) {
        next = {};
        target[key] = next;
      }
      deepMerge(next as Record<string, unknown>, value);
    } else {
      // 直接覆盖非对象字段（数组/基础类型）
      target[key] = value;
    }
  });
  return target;
};

export const deepRemove = (
  target: Record<string, unknown>,
  source: Record<string, unknown>,
) => {
  Object.entries(source).forEach(([key, value]) => {
    if (!(key in target)) return;

    const current = target[key];
    if (isPlainObject(value) && isPlainObject(current)) {
      // 只移除完全匹配的嵌套属性
      deepRemove(current, value);
      if (Object.keys(current).length === 0) {
        delete target[key];
      }
    } else if (isSubset(target[key], value)) {
      // 只有当值完全匹配时才删除
      delete target[key];
    }
  });
};

export const isSubset = (target: unknown, source: unknown): boolean => {
  if (isPlainObject(source)) {
    if (!isPlainObject(target)) return false;
    return Object.entries(source).every(([key, value]) =>
      isSubset(target[key], value),
    );
  }

  if (Array.isArray(source)) {
    if (!Array.isArray(target) || target.length !== source.length) return false;
    return source.every((item, index) => isSubset(target[index], item));
  }

  return target === source;
};

export interface UpdateCommonConfigResult {
  updatedConfig: string;
  error?: string;
}

// 验证JSON配置格式
export const validateJsonConfig = (
  value: string,
  fieldName: string = i18next.t("providerForm.validation.configLabel"),
): string => {
  if (!value.trim()) {
    return "";
  }
  try {
    const parsed = JSON.parse(value);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return i18next.t("providerForm.validation.fieldMustBeObject", {
        field: fieldName,
      });
    }
    return "";
  } catch {
    return i18next.t("providerForm.validation.fieldJsonInvalid", {
      field: fieldName,
    });
  }
};

// 将通用配置片段写入/移除 settingsConfig
export const updateCommonConfigSnippet = (
  jsonString: string,
  snippetString: string,
  enabled: boolean,
): UpdateCommonConfigResult => {
  let config: Record<string, unknown>;
  try {
    config = jsonString ? JSON.parse(jsonString) : {};
  } catch {
    return {
      updatedConfig: jsonString,
      error: i18next.t("providerForm.validation.configParseFailedForCommon"),
    };
  }

  if (!snippetString.trim()) {
    return {
      updatedConfig: JSON.stringify(config, null, 2),
    };
  }

  // 使用统一的验证函数
  const snippetError = validateJsonConfig(
    snippetString,
    i18next.t("providerForm.validation.commonSnippetLabel"),
  );
  if (snippetError) {
    return {
      updatedConfig: JSON.stringify(config, null, 2),
      error: snippetError,
    };
  }

  const snippet = JSON.parse(snippetString) as Record<string, unknown>;

  if (enabled) {
    const merged = deepMerge(deepClone(config), snippet);
    return {
      updatedConfig: JSON.stringify(merged, null, 2),
    };
  }

  const cloned = deepClone(config);
  deepRemove(cloned, snippet);
  return {
    updatedConfig: JSON.stringify(cloned, null, 2),
  };
};

// 检查当前配置是否已包含通用配置片段
export const hasCommonConfigSnippet = (
  jsonString: string,
  snippetString: string,
): boolean => {
  try {
    if (!snippetString.trim()) return false;
    const config = jsonString ? JSON.parse(jsonString) : {};
    const snippet = JSON.parse(snippetString);
    if (!isPlainObject(snippet)) return false;
    return isSubset(config, snippet);
  } catch {
    return false;
  }
};
