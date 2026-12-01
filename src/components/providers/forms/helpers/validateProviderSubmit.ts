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
  initialProviderType: string | null | undefined;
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

/**
 * 当前应用自己的提交校验输入（REF-19：由应用的 adapter 提供，不再按 appId 分支）。
 * 某项缺省即表示该应用不做这一项检查。
 */
export interface AppSubmitChecks {
  /** Claude：模板变量缺失的字段标签（存在模板变量且有缺失时） */
  missingTemplateLabel?: string;
  /** OpenCode（非 OMO）/ OpenClaw / Hermes：供应商标识是主键 */
  providerKey?: {
    value: string;
    /** 错误消息的 i18n 前缀（`opencode` / `openclaw` / `hermes.form`） */
    messagePrefix: string;
    lockStateLoading: boolean;
    locked: boolean;
    existingKeys: string[];
    /** OpenCode：模型数量（为 0 时提示软性问题）；其它应用不检查 */
    modelCount?: number;
  };
  /** OpenCode OMO / OMO Slim：Other Fields 的 JSON 文本 */
  omoOtherFieldsStr?: string;
  /** Claude / Codex / Gemini：非官方供应商的端点与 API Key */
  credentials?: {
    endpoint: string;
    apiKey: string;
    /** Claude：托管认证（Copilot / Codex OAuth）的供应商可以不填 */
    managedAuthExempt: boolean;
  };
}

export interface ProviderSubmitInput {
  category: ProviderCategory | undefined;
  name: string;
  pricing: { enabled: boolean; costMultiplier?: string };
  managedAuth: { isCopilot: boolean; isCodexOauth: boolean };
  copilotAuthenticated: boolean;
  codexOauthAuthenticated: boolean;
  app: AppSubmitChecks;
}

const msg = (key: string, options?: SubmitMessage["options"]): SubmitMessage =>
  options ? { key, options } : { key };

/**
 * ProviderForm 提交前校验（REF-19：从 `handleSubmit` 抽出的纯函数）。
 * 按原有顺序检查；遇到硬拒绝立即返回（已收集的软性问题随之丢弃，与原行为一致）。
 */
export function validateProviderSubmit(
  input: ProviderSubmitInput,
): SubmitValidation {
  const { category, app } = input;
  const issues: SubmitMessage[] = [];

  // 模板变量未填：A 类（空值）
  if (app.missingTemplateLabel !== undefined) {
    issues.push(
      msg("providerForm.fillParameter", {
        label: app.missingTemplateLabel,
        defaultValue: `请填写 ${app.missingTemplateLabel}`,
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
  if (app.providerKey) {
    const keyError = validateAdditiveProviderKey({
      key: app.providerKey.value,
      messagePrefix: app.providerKey.messagePrefix,
      lockStateLoading: app.providerKey.lockStateLoading,
      locked: app.providerKey.locked,
      existingKeys: app.providerKey.existingKeys,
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
    if (app.providerKey.modelCount === 0) {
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
  if (app.omoOtherFieldsStr !== undefined && app.omoOtherFieldsStr.trim()) {
    try {
      if (!parseOmoOtherFieldsObject(app.omoOtherFieldsStr)) {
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
  const { credentials } = app;
  if (credentials && category !== "official" && category !== "cloud_provider") {
    const exempt = credentials.managedAuthExempt;
    const endpointRequired = exempt ? !isCodexOauth : true;
    const apiKeyRequired = exempt ? !isCopilot && !isCodexOauth : true;
    if (endpointRequired && !credentials.endpoint.trim()) {
      issues.push(
        msg("providerForm.endpointRequired", {
          defaultValue: "非官方供应商请填写 API 端点",
        }),
      );
    }
    if (apiKeyRequired && !credentials.apiKey.trim()) {
      issues.push(
        msg("providerForm.apiKeyRequired", {
          defaultValue: "非官方供应商请填写 API Key",
        }),
      );
    }
  }

  return { kind: "issues", issues };
}
