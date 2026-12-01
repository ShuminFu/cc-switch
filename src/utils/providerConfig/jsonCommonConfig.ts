// JSON / TOML common-config snippet helpers (REF-17, split from providerConfigUtils.ts)

import { deepClone } from "@/utils/deepClone";
import { normalizeTomlText } from "@/utils/textNormalization";
import { parse as parseToml } from "smol-toml";
import i18n from "i18next";

type JsonObject = Record<string, unknown>;

const isPlainObject = (value: unknown): value is JsonObject => {
  return Object.prototype.toString.call(value) === "[object Object]";
};

const deepMerge = (target: JsonObject, source: JsonObject): JsonObject => {
  Object.entries(source).forEach(([key, value]) => {
    if (isPlainObject(value)) {
      const existing = target[key];
      const nested: JsonObject = isPlainObject(existing) ? existing : {};
      target[key] = nested;
      deepMerge(nested, value);
    } else {
      // 直接覆盖非对象字段（数组/基础类型）
      target[key] = value;
    }
  });
  return target;
};

const deepRemove = (target: JsonObject, source: JsonObject) => {
  Object.entries(source).forEach(([key, value]) => {
    if (!(key in target)) return;

    const nested = target[key];
    if (isPlainObject(value) && isPlainObject(nested)) {
      // 只移除完全匹配的嵌套属性
      deepRemove(nested, value);
      if (Object.keys(nested).length === 0) {
        delete target[key];
      }
    } else if (isSubset(target[key], value)) {
      // 只有当值完全匹配时才删除
      delete target[key];
    }
  });
};

const isSubset = (target: unknown, source: unknown): boolean => {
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
  fieldName: string = i18n.t("validation.fieldConfig"),
): string => {
  if (!value.trim()) {
    return "";
  }
  try {
    const parsed = JSON.parse(value);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return i18n.t("validation.fieldMustBeObject", { field: fieldName });
    }
    return "";
  } catch {
    return i18n.t("validation.fieldJsonInvalid", { field: fieldName });
  }
};

// 将通用配置片段写入/移除 settingsConfig
export const updateCommonConfigSnippet = (
  jsonString: string,
  snippetString: string,
  enabled: boolean,
): UpdateCommonConfigResult => {
  let config: JsonObject;
  try {
    config = jsonString ? JSON.parse(jsonString) : {};
  } catch (err) {
    return {
      updatedConfig: jsonString,
      error: i18n.t("validation.commonConfigApplyFailed"),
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
    i18n.t("validation.fieldCommonSnippet"),
  );
  if (snippetError) {
    return {
      updatedConfig: JSON.stringify(config, null, 2),
      error: snippetError,
    };
  }

  const snippet = JSON.parse(snippetString) as JsonObject;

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
  } catch (err) {
    return false;
  }
};

// ========== TOML Config Utilities ==========

// TOML 片段的合并/剥离必须走后端命令（configApi.updateTomlCommonConfigSnippet，
// toml_edit 保注释保键序）。禁止在前端用 smol-toml parse→merge→stringify
// 整文档重序列化：注释全丢、键序重排、还会生成多余的空父表头。

// Check if TOML config already contains the common config snippet (structural subset check)
export const hasTomlCommonConfigSnippet = (
  tomlString: string,
  snippetString: string,
): boolean => {
  if (!snippetString.trim()) return false;

  try {
    const config = parseToml(normalizeTomlText(tomlString || ""));
    const snippet = parseToml(normalizeTomlText(snippetString));
    return isSubset(config, snippet);
  } catch {
    // Fallback to text-based matching if TOML parsing fails
    const norm = (s: string) => s.replace(/\s+/g, " ").trim();
    return norm(tomlString).includes(norm(snippetString));
  }
};
