/**
 * 预设供应商配置模板
 */
import { ProviderCategory } from "../types";
import {
  buildClaudePreset,
  VENDORS,
  type AppPresetFields,
  vendorBaseUrl,
  type VendorMeta,
} from "./vendors";

export interface TemplateValueConfig {
  label: string;
  placeholder: string;
  defaultValue?: string;
  editorValue: string;
}

/**
 * 预设供应商的视觉主题配置
 */
export interface PresetTheme {
  /** 图标类型：'claude' | 'codex' | 'gemini' | 'generic' */
  icon?: "claude" | "codex" | "gemini" | "generic";
  /** 背景色（选中状态），支持 Tailwind 类名或 hex 颜色 */
  backgroundColor?: string;
  /** 文字色（选中状态），支持 Tailwind 类名或 hex 颜色 */
  textColor?: string;
}

export interface ProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  // 新增：第三方/聚合等可单独配置获取 API Key 的链接
  apiKeyUrl?: string;
  settingsConfig: object;
  isOfficial?: boolean; // 标识是否为官方预设
  isPartner?: boolean; // 标识是否为商业合作伙伴
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string; // 合作伙伴促销信息的 i18n key
  category?: ProviderCategory; // 新增：分类
  // 新增：指定该预设所使用的 API Key 字段名（默认 ANTHROPIC_AUTH_TOKEN）
  apiKeyField?: "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";
  // 新增：模板变量定义，用于动态替换配置中的值
  templateValues?: Record<string, TemplateValueConfig>; // editorValue 存储编辑器中的实时输入值
  // 新增：请求地址候选列表（用于地址管理/测速）
  endpointCandidates?: string[];
  // 新增：视觉主题配置
  theme?: PresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色

  // Claude API 格式（仅 Claude 供应商使用）
  // - "anthropic" (默认): Anthropic Messages API 格式，直接透传
  // - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
  // - "openai_responses": OpenAI Responses API 格式，需要格式转换
  // - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
  apiFormat?:
    | "anthropic"
    | "openai_chat"
    | "openai_responses"
    | "gemini_native";

  // 供应商类型标识（用于特殊供应商检测）
  // - "github_copilot": GitHub Copilot 供应商（需要 OAuth 认证）
  // - "codex_oauth": OpenAI Codex via ChatGPT Plus/Pro 反代（需要 OAuth 认证）
  providerType?: "github_copilot" | "codex_oauth";

  // 是否需要 OAuth 认证（而非 API Key）
  requiresOAuth?: boolean;

  // 是否在 UI 中隐藏该预设（预设仍存在，仅不在列表中显示）
  hidden?: boolean;

  // 获取模型列表使用的完整 URL（覆写自动候选逻辑）
  // 缺省时后端基于 baseURL 自动尝试 /v1/models、/models 以及剥离已知兼容子路径后的变体。
  modelsUrl?: string;
}

/** Claude Code model env vars of a preset; unset roles use `model`. */
interface ClaudePresetModels {
  model: string;
  haiku?: string;
  sonnet?: string;
  opus?: string;
}

/** Fields of a Claude Code preset template (CCS-212). */
type ClaudePresetOptions = Omit<
  AppPresetFields<ProviderPreset>,
  "settingsConfig"
> & {
  /** Defaults to the vendor's base URL. */
  baseUrl?: string;
  /** One model for every role (`ANTHROPIC_MODEL` and the role defaults). */
  model?: string;
  /** Per-role models. */
  models?: ClaudePresetModels;
  /** Extra env vars, written after the base URL, key and models. */
  env?: Record<string, string | number>;
  /** Extra settings.json keys, written after `env`. */
  settings?: Record<string, unknown>;
};

/**
 * Claude Code `settingsConfig.env`: `baseUrl`, the empty API key under
 * `apiKeyField`, the model vars, then the extra vars.
 */
function claudePreset(
  vendor: VendorMeta,
  {
    baseUrl,
    model,
    models,
    env,
    settings,
    ...fields
  }: ClaudePresetOptions = {},
): ProviderPreset {
  const roles = models ?? (model === undefined ? undefined : { model });
  return buildClaudePreset(vendor, {
    ...fields,
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: baseUrl ?? vendorBaseUrl(vendor),
        [fields.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN"]: "",
        ...(roles && {
          ANTHROPIC_MODEL: roles.model,
          ANTHROPIC_DEFAULT_HAIKU_MODEL: roles.haiku ?? roles.model,
          ANTHROPIC_DEFAULT_SONNET_MODEL: roles.sonnet ?? roles.model,
          ANTHROPIC_DEFAULT_OPUS_MODEL: roles.opus ?? roles.model,
        }),
        ...env,
      },
      ...settings,
    },
  });
}

export const providerPresets: ProviderPreset[] = [
  {
    name: "Claude Official",
    websiteUrl: "https://www.anthropic.com/claude-code",
    settingsConfig: {
      env: {},
    },
    isOfficial: true, // 明确标识为官方预设
    category: "official",
    theme: {
      icon: "claude",
      backgroundColor: "#D97757",
      textColor: "#FFFFFF",
    },
    icon: "anthropic",
    iconColor: "#D4915D",
  },
  claudePreset(VENDORS.shengsuanyun, {
    models: {
      model: "anthropic/claude-sonnet-5",
      haiku: "anthropic/claude-haiku-4.5",
      opus: "anthropic/claude-opus-4.8",
    },
  }),
  claudePreset(VENDORS.patewayai, { apiKeyField: "ANTHROPIC_API_KEY" }),
  claudePreset(VENDORS.huoshan, { model: "ark-code-latest" }),
  claudePreset(VENDORS.byteplus, { model: "ark-code-latest" }),
  claudePreset(VENDORS.doubaoseed, {
    env: {
      API_TIMEOUT_MS: "3000000",
      ANTHROPIC_MODEL: "doubao-seed-2-1-pro-260628",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "doubao-seed-2-1-pro-260628",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "doubao-seed-2-1-pro-260628",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "doubao-seed-2-1-pro-260628",
    },
  }),
  claudePreset(VENDORS.ccsub),
  claudePreset(VENDORS.subrouter),
  claudePreset(VENDORS.unity2Ai),
  claudePreset(VENDORS.qiniu, {
    endpointCandidates: ["https://api.qnaigc.com", "https://api.modelink.ai"],
  }),
  claudePreset(VENDORS.fennoai),
  claudePreset(VENDORS.zetaapi),
  claudePreset(VENDORS.teamorouter),
  claudePreset(VENDORS.amux),
  claudePreset(VENDORS.geminiNative, {
    model: "gemini-3.5-flash",
    apiKeyField: "ANTHROPIC_API_KEY",
    apiFormat: "gemini_native",
  }),
  // Anthropic 兼容层挂在 /anthropic 子路径；/models 是根上独立端点
  claudePreset(VENDORS.deepseek, {
    models: { model: "deepseek-v4-pro", haiku: "deepseek-v4-flash" },
    modelsUrl: "https://api.deepseek.com/models",
    iconColor: "#1E88E5",
  }),
  claudePreset(VENDORS.opencodeGo, {
    model: "deepseek-v4-flash",
    apiFormat: "openai_chat",
    endpointCandidates: ["https://opencode.ai/zen/go"],
  }),
  claudePreset(VENDORS.zhipuGlm, { model: "glm-5.1" }),
  claudePreset(VENDORS.zhipuGlmEn, { model: "glm-5.1" }),
  claudePreset(VENDORS.baiduQianfanCodingPlan, {
    model: "qianfan-code-latest",
    endpointCandidates: ["https://qianfan.baidubce.com/anthropic/coding"],
  }),
  claudePreset(VENDORS.bailian, {
    baseUrl: "https://dashscope.aliyuncs.com/apps/anthropic",
  }),
  claudePreset(VENDORS.bailianForCoding),
  claudePreset(VENDORS.kimi, {
    baseUrl: "https://api.moonshot.cn/anthropic",
    model: "kimi-k2.7-code",
  }),
  // CLAUDE_CODE_MAX_CONTEXT_TOKENS 只对非 claude- 前缀模型 id 生效，
  // 必须显式路由端点别名 kimi-for-coding（与 codex/hermes/opencode 预设一致）
  // 双键钉 256K：压缩窗口=min(模型窗口,值)，与窗口同值时行为等价于不设，
  // 但显式钉住可屏蔽远程实验下发的更小压缩点；调整直接改 JSON，不出表单字段
  claudePreset(VENDORS.kimiForCoding, {
    model: "kimi-for-coding",
    env: {
      CLAUDE_CODE_MAX_CONTEXT_TOKENS: "262144",
      CLAUDE_CODE_AUTO_COMPACT_WINDOW: "262144",
    },
  }),
  claudePreset(
    {
      name: "StepFun",
      websiteUrl: "https://platform.stepfun.com/step-plan",
      apiKeyUrl: "https://platform.stepfun.com/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#16D6D2",
    },
    {
      baseUrl: "https://api.stepfun.com/step_plan",
      model: "step-3.5-flash-2603",
      endpointCandidates: ["https://api.stepfun.com/step_plan"],
    },
  ),
  claudePreset(VENDORS.stepfunEn, {
    model: "step-3.5-flash-2603",
    endpointCandidates: ["https://api.stepfun.ai/step_plan"],
  }),
  claudePreset(VENDORS.modelscope, { model: "ZhipuAI/GLM-5.1" }),
  claudePreset(VENDORS.katCoder, {
    models: { model: "KAT-Coder-Pro V1", haiku: "KAT-Coder-Air V1" },
    templateValues: {
      ENDPOINT_ID: {
        label: "Vanchin Endpoint ID",
        placeholder: "ep-xxx-xxx",
        defaultValue: "",
        editorValue: "",
      },
    },
  }),
  claudePreset(VENDORS.longcat, {
    baseUrl: "https://api.longcat.chat/anthropic",
    env: {
      ANTHROPIC_MODEL: "LongCat-2.0",
      ANTHROPIC_SMALL_FAST_MODEL: "LongCat-2.0",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "LongCat-2.0",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "LongCat-2.0",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "LongCat-2.0",
      CLAUDE_CODE_MAX_OUTPUT_TOKENS: "131072",
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
    },
  }),
  claudePreset(VENDORS.minimax, {
    baseUrl: "https://api.minimaxi.com/anthropic",
    env: {
      API_TIMEOUT_MS: "3000000",
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
      ANTHROPIC_MODEL: "MiniMax-M2.7",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "MiniMax-M2.7",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "MiniMax-M2.7",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "MiniMax-M2.7",
    },
  }),
  claudePreset(VENDORS.minimaxEn, {
    baseUrl: "https://api.minimax.io/anthropic",
    env: {
      API_TIMEOUT_MS: "3000000",
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
      ANTHROPIC_MODEL: "MiniMax-M2.7",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "MiniMax-M2.7",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "MiniMax-M2.7",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "MiniMax-M2.7",
    },
  }),
  claudePreset(VENDORS.bailing, { model: "Ling-2.5-1T" }),
  // 说明：该供应商使用 ANTHROPIC_API_KEY（而非 ANTHROPIC_AUTH_TOKEN）
  // 请求地址候选（用于地址管理/测速），用户可自行选择/覆盖
  claudePreset(VENDORS.aihubmix, {
    apiKeyUrl: "https://aihubmix.com",
    apiKeyField: "ANTHROPIC_API_KEY",
    endpointCandidates: ["https://aihubmix.com", "https://api.aihubmix.com"],
    icon: "aihubmix",
    iconColor: "#006FFB",
  }),
  claudePreset(VENDORS.cherryin, {
    models: {
      model: "anthropic/claude-sonnet-5",
      haiku: "anthropic/claude-haiku-4.5",
      opus: "anthropic/claude-opus-4.8",
    },
    endpointCandidates: ["https://open.cherryin.net"],
  }),
  claudePreset(VENDORS.siliconflow, { model: "Pro/MiniMaxAI/MiniMax-M2.7" }),
  claudePreset(VENDORS.siliconflowEn, { model: "MiniMaxAI/MiniMax-M2.7" }),
  // 请求地址候选（用于地址管理/测速），用户可自行选择/覆盖
  claudePreset(VENDORS.dmxapi, {
    apiKeyUrl: "https://www.dmxapi.cn",
    endpointCandidates: ["https://www.dmxapi.cn", "https://api.dmxapi.cn"],
  }),
  // 请求地址候选（用于地址管理/测速）
  claudePreset(VENDORS.packycode, {
    endpointCandidates: [
      "https://www.packyapi.com",
      "https://api-slb.packyapi.com",
    ],
  }),
  claudePreset(VENDORS.apikeyFun, {
    env: { CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1" },
    endpointCandidates: ["https://api.apikey.fun", "https://slb.apikey.fun"],
  }),
  claudePreset(VENDORS.apinebula, {
    env: { CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1" },
    endpointCandidates: ["https://apinebula.com"],
  }),
  claudePreset(VENDORS.atlascloud, {
    model: "zai-org/glm-5.1",
    env: { CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS: "1" },
    endpointCandidates: ["https://api.atlascloud.ai"],
  }),
  claudePreset(VENDORS.sudocode, {
    env: { API_TIMEOUT_MS: "300000" },
    endpointCandidates: ["https://api.sudocode.chat"],
  }),
  claudePreset(VENDORS.claudeapi),
  claudePreset(VENDORS.code0),
  claudePreset(VENDORS.nekocode),
  claudePreset(VENDORS.claudecn),
  claudePreset(VENDORS.runapi),
  claudePreset(VENDORS.relaxycode),
  claudePreset(VENDORS.cubence, {
    endpointCandidates: [
      "https://api.cubence.com",
      "https://api-cf.cubence.com",
      "https://api-dmit.cubence.com",
      "https://api-bwg.cubence.com",
    ],
  }),
  // 请求地址候选（用于地址管理/测速）
  claudePreset(VENDORS.aigocode, {
    endpointCandidates: ["https://api.aigocode.com"],
  }),
  claudePreset(VENDORS.rightcode),
  claudePreset(VENDORS.aicodemirror, {
    endpointCandidates: [
      "https://api.aicodemirror.com/api/claudecode",
      "https://api.claudecode.net.cn/api/claudecode",
    ],
    category: "third_party",
  }),
  claudePreset(VENDORS.crazyrouter, {
    endpointCandidates: ["https://cn.crazyrouter.com"],
    category: "third_party",
  }),
  claudePreset(VENDORS.sssaicode, {
    endpointCandidates: [
      "https://node-hk.sssaicodeapi.com/api",
      "https://node-hk.sssaiapi.com/api",
      "https://node-cf.sssaicodeapi.com/api",
    ],
  }),
  claudePreset(VENDORS.compshare, {
    endpointCandidates: ["https://api.modelverse.cn"],
  }),
  claudePreset(VENDORS.compshareCodingPlan, {
    endpointCandidates: ["https://cp.compshare.cn"],
  }),
  claudePreset(VENDORS.micu, {
    endpointCandidates: ["https://www.micuapi.ai"],
  }),
  claudePreset(VENDORS.etokAi),
  buildClaudePreset(VENDORS.eFlowcode, {
    settingsConfig: {
      effortLevel: "high",
      env: {
        ANTHROPIC_AUTH_TOKEN: "",
        ANTHROPIC_BASE_URL: "https://e-flowcode.cc",
      },
      enabledPlugins: {
        "superpowers@superpowers-marketplace": true,
      },
      includeCoAuthoredBy: false,
      ENABLE_TOOL_SEARCH: true,
      skipWebFetchPreflight: true,
    },
    endpointCandidates: ["https://e-flowcode.cc"],
  }),
  claudePreset(VENDORS.openrouter, {
    models: {
      model: "anthropic/claude-sonnet-5",
      haiku: "anthropic/claude-haiku-4.5",
      opus: "anthropic/claude-opus-4.8",
    },
    iconColor: "#6566F1",
  }),
  claudePreset(VENDORS.therouter, {
    env: {
      ANTHROPIC_API_KEY: "",
      ANTHROPIC_MODEL: "anthropic/claude-sonnet-5",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "anthropic/claude-haiku-4.5",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "anthropic/claude-sonnet-5",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "anthropic/claude-opus-4.8",
    },
    endpointCandidates: ["https://api.therouter.ai"],
  }),
  claudePreset(VENDORS.novitaAi, {
    model: "zai-org/glm-5.1",
    endpointCandidates: ["https://api.novita.ai/anthropic"],
  }),
  buildClaudePreset(VENDORS.githubCopilot, {
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.githubcopilot.com",
        ANTHROPIC_MODEL: "claude-sonnet-5",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-haiku-4.5",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-5",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-sonnet-5",
      },
    },
    apiFormat: "openai_chat",
    providerType: "github_copilot",
    requiresOAuth: true,
  }),
  buildClaudePreset(VENDORS.codex, {
    settingsConfig: {
      env: {
        // base_url 由代理后端强制重写为 chatgpt.com/backend-api/codex
        // 用户无需配置
        ANTHROPIC_BASE_URL: "https://chatgpt.com/backend-api/codex",
        ANTHROPIC_MODEL: "gpt-5.6",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "gpt-5.6-luna",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "gpt-5.6",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "gpt-5.6",
        // Claude Code falls back to a 200K context window for unrecognized
        // non-Claude model ids. The ChatGPT Codex backend catalogs gpt-5.6
        // at a 372K window with a ~353K effective budget (openai/codex#31860),
        // not the 1.05M API window. Pin both knobs: the compact window equals
        // min(model window, value), so matching the window is behavior-neutral
        // today but shields the compact trigger from remote-config experiments.
        // Tweak these directly in the JSON editor; no form fields on purpose.
        CLAUDE_CODE_MAX_CONTEXT_TOKENS: "372000",
        CLAUDE_CODE_AUTO_COMPACT_WINDOW: "372000",
      },
    },
    apiFormat: "openai_responses",
    providerType: "codex_oauth",
    requiresOAuth: true,
  }),
  claudePreset(VENDORS.nvidia, {
    model: "moonshotai/kimi-k2.5",
    apiFormat: "openai_chat",
  }),
  claudePreset(VENDORS.pipellm, {
    models: {
      model: "claude-opus-4-8",
      haiku: "claude-haiku-4-5-20251001",
      sonnet: "claude-sonnet-5",
    },
    settings: { includeCoAuthoredBy: false },
  }),
  claudePreset(VENDORS.xiaomiMimo, {
    baseUrl: "https://api.xiaomimimo.com/anthropic",
    model: "mimo-v2.5-pro",
  }),
  claudePreset(VENDORS.xiaomiMimoTokenPlanChina, {
    baseUrl: "https://token-plan-cn.xiaomimimo.com/anthropic",
    model: "mimo-v2.5-pro",
  }),
  {
    name: "AWS Bedrock (AKSK)",
    websiteUrl: "https://aws.amazon.com/bedrock/",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL:
          "https://bedrock-runtime.${AWS_REGION}.amazonaws.com",
        AWS_ACCESS_KEY_ID: "${AWS_ACCESS_KEY_ID}",
        AWS_SECRET_ACCESS_KEY: "${AWS_SECRET_ACCESS_KEY}",
        AWS_REGION: "${AWS_REGION}",
        ANTHROPIC_MODEL: "global.anthropic.claude-opus-4-8",
        ANTHROPIC_DEFAULT_HAIKU_MODEL:
          "global.anthropic.claude-haiku-4-5-20251001-v1:0",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "global.anthropic.claude-sonnet-5",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "global.anthropic.claude-opus-4-8",
        CLAUDE_CODE_USE_BEDROCK: "1",
      },
    },
    category: "cloud_provider",
    templateValues: {
      AWS_REGION: {
        label: "AWS Region",
        placeholder: "us-west-2",
        editorValue: "us-west-2",
      },
      AWS_ACCESS_KEY_ID: {
        label: "Access Key ID",
        placeholder: "AKIA...",
        editorValue: "",
      },
      AWS_SECRET_ACCESS_KEY: {
        label: "Secret Access Key",
        placeholder: "your-secret-key",
        editorValue: "",
      },
    },
    icon: "aws",
    iconColor: "#FF9900",
  },
  {
    name: "AWS Bedrock (API Key)",
    websiteUrl: "https://aws.amazon.com/bedrock/",
    settingsConfig: {
      apiKey: "",
      env: {
        ANTHROPIC_BASE_URL:
          "https://bedrock-runtime.${AWS_REGION}.amazonaws.com",
        AWS_REGION: "${AWS_REGION}",
        ANTHROPIC_MODEL: "global.anthropic.claude-opus-4-8",
        ANTHROPIC_DEFAULT_HAIKU_MODEL:
          "global.anthropic.claude-haiku-4-5-20251001-v1:0",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "global.anthropic.claude-sonnet-5",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "global.anthropic.claude-opus-4-8",
        CLAUDE_CODE_USE_BEDROCK: "1",
      },
    },
    category: "cloud_provider",
    templateValues: {
      AWS_REGION: {
        label: "AWS Region",
        placeholder: "us-west-2",
        editorValue: "us-west-2",
      },
    },
    icon: "aws",
    iconColor: "#FF9900",
  },
];
