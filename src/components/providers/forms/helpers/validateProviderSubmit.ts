import type { AppId } from "@/lib/api";
import type { ProviderCategory } from "@/types";
import { isNonNegativeDecimalString } from "@/types/usage";
import { parseOmoOtherFieldsObject } from "@/types/omo";
import { validateAdditiveProviderKey } from "./additiveProviderKey";

/** 待翻译的消息：i18n key + 插值参数（参数可以是嵌套消息） */
export interface SubmitMessage {
  key: string;
  options?: Record<string, string | number | SubmitMessage>;
}

/**
 * 提交前校验结果（REF-19）：
 * - `reject`：硬拒绝（B 类：保存下去数据就坏了 / 根本无法建立），提示后中止；
 * - `issues`：软性问题（A 类：业务约束，用户可选择仍要保存），可能为空。
 */
export type SubmitValidation =
  | { kind: "reject"; message: SubmitMessage }
  | { kind: "issues"; issues: SubmitMessage[] };

/** 托管认证供应商识别（Copilot / Codex OAuth），提交校验与构造 payload 共用 */
export function detectManagedAuth(input: {
  presetProviderType: string | undefined;
  initialProviderType: string | undefined;
  baseUrl: string;
}): { isCopilot: boolean; isCodexOauth: boolean } {
  return {
    isCopilot:
      input.presetProviderType === "github_copilot" ||
      input.initialProviderType === "github_copilot" ||
      input.baseUrl.includes("githubcopilot.com"),
    isCodexOauth:
      input.presetProviderType === "codex_oauth" ||
      input.initialProviderType === "codex_oauth",
  };
}

export interface ProviderSubmitInput {
  appId: AppId;
  category: ProviderCategory | undefined;
  name: string;
  /** Claude 模板变量缺失的字段标签（仅 Claude 且存在模板变量时由调用方计算） */
  missingTemplateLabel: string | undefined;
  pricing: { enabled: boolean; costMultiplier?: string };
  isAnyOmoCategory: boolean;
  providerKey: {
    /** 当前应用表单里的 providerKey（OpenCode / OpenClaw / Hermes） */
    value: string;
    lockStateLoading: boolean;
    locked: boolean;
    existingKeys: string[];
  };
  opencodeModelCount: number;
  managedAuth: { isCopilot: boolean; isCodexOauth: boolean };
  copilotAuthenticated: boolean;
  codexOauthAuthenticated: boolean;
  omoOtherFieldsStr: string;
  /** 当前应用的端点与 API Key（Claude / Codex / Gemini） */
  endpoint: string;
  apiKey: string;
}

const PROVIDER_KEY_PREFIX: Partial<Record<AppId, string>> = {
  opencode: "opencode",
  openclaw: "openclaw",
  hermes: "hermes.form",
};

const msg = (key: string, options?: SubmitMessage["options"]): SubmitMessage =>
  options ? { key, options } : { key };

/**
 * ProviderForm 提交前校验（REF-19：从 `handleSubmit` 抽出的纯函数）。
 * 按原有顺序检查；遇到硬拒绝立即返回（已收集的软性问题随之丢弃，与原行为一致）。
 */
export function validateProviderSubmit(
  input: ProviderSubmitInput,
): SubmitValidation {
  const { appId, category } = input;
  const issues: SubmitMessage[] = [];

  // 模板变量未填：A 类（空值）
  if (appId === "claude" && input.missingTemplateLabel !== undefined) {
    issues.push(
      msg("providerForm.fillParameter", {
        label: input.missingTemplateLabel,
        defaultValue: `请填写 ${input.missingTemplateLabel}`,
      }),
    );
  }

  // 供应商名空：A 类
  if (!input.name.trim()) {
    issues.push(
      msg("providerForm.fillSupplierName", {
        defaultValue: "请填写供应商名称",
      }),
    );
  }

  const costMultiplier = input.pricing.costMultiplier?.trim();
  if (
    input.pricing.enabled &&
    costMultiplier &&
    !isNonNegativeDecimalString(costMultiplier)
  ) {
    return {
      kind: "reject",
      message: msg("settings.globalProxy.defaultCostMultiplierInvalid", {
        defaultValue: "成本倍率必须为非负数",
      }),
    };
  }

  // opencode / openclaw / hermes：providerKey 是主键，空或格式不合法都属于
  // 完整性约束，保留硬拒绝（mutations 层也会 throw）
  const keyPrefix = PROVIDER_KEY_PREFIX[appId];
  if (keyPrefix && !(appId === "opencode" && input.isAnyOmoCategory)) {
    const keyError = validateAdditiveProviderKey({
      key: input.providerKey.value,
      messagePrefix: keyPrefix,
      lockStateLoading: input.providerKey.lockStateLoading,
      locked: input.providerKey.locked,
      existingKeys: input.providerKey.existingKeys,
    });
    if (keyError) {
      return {
        kind: "reject",
        message:
          keyError === "providerForm.providerKeyStatusLoading"
            ? msg(keyError, {
                defaultValue: "正在加载供应商标识状态，请稍后再试",
              })
            : msg(keyError),
      };
    }
    if (appId === "opencode" && input.opencodeModelCount === 0) {
      issues.push(msg("opencode.modelsRequired"));
    }
  }

  // OAuth 未登录：B 类（token 根本不存在，保存了也没法建立）
  const { isCopilot, isCodexOauth } = input.managedAuth;
  if (isCopilot && !input.copilotAuthenticated) {
    return {
      kind: "reject",
      message: msg("copilot.loginRequired", {
        defaultValue: "请先登录 GitHub Copilot",
      }),
    };
  }
  if (isCodexOauth && !input.codexOauthAuthenticated) {
    return {
      kind: "reject",
      message: msg("codexOauth.loginRequired", {
        defaultValue: "请先登录 ChatGPT 账号",
      }),
    };
  }

  // OMO Other Fields JSON：B 类（格式错了保存下去数据就坏了）
  if (
    appId === "opencode" &&
    input.isAnyOmoCategory &&
    input.omoOtherFieldsStr.trim()
  ) {
    try {
      if (!parseOmoOtherFieldsObject(input.omoOtherFieldsStr)) {
        return {
          kind: "reject",
          message: msg("omo.jsonMustBeObject", {
            field: msg("omo.otherFields", { defaultValue: "Other Config" }),
            defaultValue: "{{field}} must be a JSON object",
          }),
        };
      }
    } catch {
      return {
        kind: "reject",
        message: msg("omo.invalidJson", {
          defaultValue: "Other Fields contains invalid JSON",
        }),
      };
    }
  }

  // 非官方供应商端点 / API Key 空：A 类
  // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
  if (category !== "official" && category !== "cloud_provider") {
    const isClaude = appId === "claude";
    if (isClaude || appId === "codex" || appId === "gemini") {
      const endpointRequired = isClaude ? !isCodexOauth : true;
      const apiKeyRequired = isClaude ? !isCopilot && !isCodexOauth : true;
      if (endpointRequired && !input.endpoint.trim()) {
        issues.push(
          msg("providerForm.endpointRequired", {
            defaultValue: "非官方供应商请填写 API 端点",
          }),
        );
      }
      if (apiKeyRequired && !input.apiKey.trim()) {
        issues.push(
          msg("providerForm.apiKeyRequired", {
            defaultValue: "非官方供应商请填写 API Key",
          }),
        );
      }
    }
  }

  return { kind: "issues", issues };
}
