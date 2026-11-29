/**
 * Codex 预设供应商配置模板
 */
import { ProviderCategory } from "../types";
import type {
  CodexApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
} from "../types";
import type { PresetTheme } from "./claudeProviderPresets";
import {
  buildCodexPreset,
  VENDORS,
  type AppPresetFields,
  vendorBaseUrl,
  type VendorMeta,
} from "./vendors";

export interface CodexProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  // 第三方供应商可提供单独的获取 API Key 链接
  apiKeyUrl?: string;
  auth: Record<string, unknown>; // 将写入 ~/.codex/auth.json
  config: string; // 将写入 ~/.codex/config.toml（TOML 字符串）
  isOfficial?: boolean; // 标识是否为官方预设
  isPartner?: boolean; // 标识是否为商业合作伙伴
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string; // 合作伙伴促销信息的 i18n key
  category?: ProviderCategory; // 新增：分类
  isCustomTemplate?: boolean; // 标识是否为自定义模板
  // 新增：请求地址候选列表（用于地址管理/测速）
  endpointCandidates?: string[];
  // 新增：视觉主题配置
  theme?: PresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色
  // Codex API 格式
  apiFormat?: CodexApiFormat;
  // Codex Chat 本地路由模式下的模型目录
  modelCatalog?: CodexCatalogModel[];
  // Codex Responses -> Chat Completions reasoning capability defaults
  codexChatReasoning?: CodexChatReasoning;
  // Session-based prompt-cache routing override for Chat Completions upstreams
  promptCacheRouting?: PromptCacheRoutingMode;
}

/**
 * 生成第三方供应商的 auth.json
 */
export function generateThirdPartyAuth(
  apiKey: string,
): Record<string, unknown> {
  return {
    OPENAI_API_KEY: apiKey || "",
  };
}

/**
 * 生成第三方供应商的 config.toml
 */
export function generateThirdPartyConfig(
  providerName: string,
  baseUrl: string,
  modelName = "gpt-5.5",
  {
    reviewModel = false,
    reasoningEffort = "high",
  }: {
    /** Also pin `review_model` to the model. */
    reviewModel?: boolean;
    /** `model_reasoning_effort`; `null` leaves the line out. */
    reasoningEffort?: string | null;
  } = {},
): string {
  const tomlString = (value: string) => JSON.stringify(value);
  const lines = [
    `model = ${tomlString(modelName)}`,
    ...(reviewModel ? [`review_model = ${tomlString(modelName)}`] : []),
    ...(reasoningEffort === null
      ? []
      : [`model_reasoning_effort = ${tomlString(reasoningEffort)}`]),
  ];

  return `model_provider = "custom"
${lines.join("\n")}
disable_response_storage = true

[model_providers.custom]
name = ${tomlString(providerName)}
base_url = ${tomlString(baseUrl)}
wire_api = "responses"
requires_openai_auth = true`;
}

/**
 * A model catalog entry: a bare model id, `[model, displayName,
 * contextWindow]`, or the entry spelled out.
 */
type CodexCatalogEntry =
  | string
  | readonly [model: string, displayName: string, contextWindow: number]
  | {
      model: string;
      displayName?: string;
      contextWindow?: number;
      // Native Responses (direct) overrides for the generated
      // model-catalogs.json. Omitted input modalities are inferred by the
      // backend: confirmed text-only models stay text-only; everything else
      // defaults to text+image.
      supportsParallelToolCalls?: boolean;
      inputModalities?: string[];
      // Vendor's OFFICIAL base_instructions; omit to inherit the neutral
      // template default. Required by Codex, so the backend always emits one.
      baseInstructions?: string;
    };

function modelCatalog(models: CodexCatalogEntry[]): CodexCatalogModel[] {
  return models.map((item) => {
    if (typeof item === "string") return { model: item };
    const entry =
      "model" in item
        ? item
        : { model: item[0], displayName: item[1], contextWindow: item[2] };
    return {
      model: entry.model,
      displayName: entry.displayName,
      contextWindow: entry.contextWindow,
      supportsParallelToolCalls: entry.supportsParallelToolCalls,
      inputModalities: entry.inputModalities,
      baseInstructions: entry.baseInstructions,
    };
  });
}

/**
 * Chat Completions reasoning of upstreams that toggle thinking but take no
 * effort parameter. Returns a fresh object on every call.
 */
const thinkingWithoutEffort = (): CodexChatReasoning => ({
  supportsThinking: true,
  supportsEffort: false,
  thinkingParam: "thinking",
  effortParam: "none",
  outputFormat: "reasoning_content",
});

/** Fields of a third-party Codex preset template (CCS-212). */
type CodexPresetOptions = Omit<
  AppPresetFields<CodexProviderPreset>,
  "auth" | "config" | "endpointCandidates"
> & {
  /** `[model_providers.custom].name` in config.toml. */
  provider: string;
  /** Defaults to the vendor's `/v1` endpoint. */
  baseUrl?: string;
  /** Defaults to the first catalog model, else `gpt-5.5`. */
  model?: string;
  /**
   * Defaults to the vendor's candidates, else `[baseUrl]`; `null` leaves the
   * preset without candidates.
   */
  endpointCandidates?: string[] | null;
  /** Model catalog for the local routing / direct Responses modes. */
  catalog?: CodexCatalogEntry[];
  /** Also pin `review_model` to the model in config.toml. */
  reviewModel?: boolean;
  /** `model_reasoning_effort` (default "high"); `null` omits it. */
  reasoningEffort?: string | null;
};

const catalogModelId = (entry?: CodexCatalogEntry) =>
  entry === undefined ? undefined : modelCatalog([entry])[0].model;

/**
 * Third-party Codex provider `provider` at `baseUrl`: empty auth.json key and
 * the standard config.toml (see {@link generateThirdPartyConfig}).
 */
function codexPreset(
  vendor: VendorMeta,
  {
    provider,
    baseUrl = vendorBaseUrl(vendor, true),
    model,
    endpointCandidates,
    catalog,
    reviewModel,
    reasoningEffort,
    ...fields
  }: CodexPresetOptions,
): CodexProviderPreset {
  const candidates =
    endpointCandidates === undefined
      ? (vendor.endpointCandidates ?? [baseUrl])
      : endpointCandidates;
  return buildCodexPreset(vendor, {
    auth: generateThirdPartyAuth(""),
    config: generateThirdPartyConfig(
      provider,
      baseUrl,
      model ?? catalogModelId(catalog?.[0]),
      { reviewModel, reasoningEffort },
    ),
    ...(candidates && { endpointCandidates: candidates }),
    ...(catalog && { modelCatalog: modelCatalog(catalog) }),
    ...fields,
  });
}

export const codexProviderPresets: CodexProviderPreset[] = [
  {
    name: "OpenAI Official",
    websiteUrl: "https://chatgpt.com/codex",
    isOfficial: true,
    category: "official",
    auth: {},
    config: ``,
    theme: {
      icon: "codex",
      backgroundColor: "#1F2937", // gray-800
      textColor: "#FFFFFF",
    },
    icon: "openai",
    iconColor: "#00A67E",
  },
  codexPreset(VENDORS.shengsuanyun, {
    provider: "shengsuanyun",
    model: "openai/gpt-5.5",
    endpointCandidates: null,
  }),
  codexPreset(VENDORS.patewayai, { provider: "patewayai" }),
  codexPreset(VENDORS.huoshan, {
    provider: "ark_agentplan",
    baseUrl: "https://ark.cn-beijing.volces.com/api/coding/v3",
    catalog: [["ark-code-latest", "Ark Code Latest", 256000]],
    apiFormat: "openai_chat",
  }),
  codexPreset(VENDORS.byteplus, {
    provider: "byteplus",
    baseUrl: "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
    catalog: [["ark-code-latest", "Ark Code Latest", 256000]],
    apiFormat: "openai_chat",
  }),
  // 火山方舟主数据面 /api/v3 原生支持 Responses API（/api/v3/responses），无需路由接管转换
  // 无官方 catalog：合成 MiMo 式（shell_command 编辑、不发 freeform apply_patch），
  // 让 Codex 直连显示模型并避免 custom 工具被网关拒绝
  codexPreset(VENDORS.doubaoseed, {
    provider: "doubaoseed",
    baseUrl: "https://ark.cn-beijing.volces.com/api/v3",
    catalog: [["doubao-seed-2-1-pro-260628", "Doubao Seed 2.1 Pro", 262144]],
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.ccsub, { provider: "ccsub" }),
  codexPreset(VENDORS.subrouter, { provider: "subrouter" }),
  codexPreset(VENDORS.unity2Ai, {
    provider: "unity2",
    baseUrl: "https://api.unity2.ai",
  }),
  codexPreset(VENDORS.qiniu, {
    provider: "qiniu",
    baseUrl: "https://api.qnaigc.com/bypass/openai/v1",
    endpointCandidates: [
      "https://api.qnaigc.com/bypass/openai/v1",
      "https://api.modelink.ai/bypass/openai/v1",
    ],
  }),
  codexPreset(VENDORS.fennoai, {
    provider: "fenno",
    baseUrl: "https://api.fenno.ai",
  }),
  codexPreset(VENDORS.zetaapi, { provider: "zetaapi" }),
  codexPreset(VENDORS.teamorouter, { provider: "teamorouter" }),
  codexPreset(VENDORS.amux, { provider: "amux" }),
  codexPreset(VENDORS.code0, { provider: "code0" }),
  codexPreset(VENDORS.nekocode, { provider: "nekocode" }),
  {
    name: "Azure OpenAI",
    websiteUrl:
      "https://learn.microsoft.com/en-us/azure/ai-foundry/openai/how-to/codex",
    category: "third_party",
    isOfficial: true,
    auth: generateThirdPartyAuth(""),
    config: `model_provider = "custom"
model = "gpt-5.5"
model_reasoning_effort = "high"
disable_response_storage = true

[model_providers.custom]
name = "Azure OpenAI"
base_url = "https://YOUR_RESOURCE_NAME.openai.azure.com/openai"
env_key = "OPENAI_API_KEY"
query_params = { "api-version" = "2025-04-01-preview" }
wire_api = "responses"
requires_openai_auth = true`,
    endpointCandidates: ["https://YOUR_RESOURCE_NAME.openai.azure.com/openai"],
    theme: {
      icon: "codex",
      backgroundColor: "#0078D4",
      textColor: "#FFFFFF",
    },
    icon: "azure",
    iconColor: "#0078D4",
  },
  codexPreset(VENDORS.deepseek, {
    provider: "deepseek",
    baseUrl: "https://api.deepseek.com",
    catalog: [
      ["deepseek-v4-flash", "DeepSeek V4 Flash", 1000000],
      ["deepseek-v4-pro", "DeepSeek V4 Pro", 1000000],
    ],
    apiKeyUrl: "https://platform.deepseek.com/api_keys",
    apiFormat: "openai_chat",
    codexChatReasoning: {
      supportsThinking: true,
      supportsEffort: true,
      thinkingParam: "thinking",
      effortParam: "reasoning_effort",
      effortValueMode: "deepseek",
      outputFormat: "reasoning_content",
    },
    iconColor: "#1E88E5",
  }),
  codexPreset(VENDORS.zhipuGlm, {
    provider: "zhipu_glm",
    baseUrl: "https://open.bigmodel.cn/api/coding/paas/v4",
    catalog: [["glm-5.2", "GLM-5.2", 200000]],
    apiFormat: "openai_chat",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  codexPreset(VENDORS.zhipuGlmEn, {
    provider: "zhipu_glm_en",
    baseUrl: "https://api.z.ai/api/coding/paas/v4",
    catalog: [["glm-5.2", "GLM-5.2", 200000]],
    apiFormat: "openai_chat",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  codexPreset(VENDORS.baiduQianfanCodingPlan, {
    provider: "qianfan_coding",
    baseUrl: "https://qianfan.baidubce.com/v2/coding",
    catalog: [["qianfan-code-latest", "Qianfan Code Latest", 131072]],
    apiFormat: "openai_chat",
  }),
  // 阿里百炼 DashScope 原生支持 OpenAI Responses API（/compatible-mode/v1/responses，同一 base_url），无需路由接管转换
  // 无官方 catalog：合成 MiMo 式（shell_command 编辑、不发 freeform apply_patch）
  codexPreset(VENDORS.bailian, {
    provider: "bailian",
    catalog: [["qwen3-coder-plus", "Qwen3 Coder Plus", 1048576]],
    apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key",
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.kimi, {
    provider: "kimi",
    catalog: [["kimi-k2.7-code", "Kimi K2.7 Code", 262144]],
    apiKeyUrl: "https://platform.kimi.com/console/api-keys?aff=cc-switch",
    apiFormat: "openai_chat",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  codexPreset(VENDORS.kimiForCoding, {
    provider: "kimi_coding",
    baseUrl: "https://api.kimi.com/coding/v1",
    catalog: [["kimi-for-coding", "Kimi For Coding", 262144]],
    apiKeyUrl: "https://www.kimi.com/code/?aff=cc-switch",
    apiFormat: "openai_chat",
    promptCacheRouting: "enabled",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  codexPreset(
    {
      name: "StepFun",
      websiteUrl: "https://platform.stepfun.com/step-plan",
      apiKeyUrl: "https://platform.stepfun.com/interface-key",
      category: "cn_official",
      icon: "stepfun",
      iconColor: "#16D6D2",
    },
    {
      provider: "stepfun",
      baseUrl: "https://api.stepfun.com/step_plan/v1",
      catalog: [
        ["step-3.7-flash", "Step 3.7 Flash", 262144],
        ["step-3.5-flash-2603", "Step 3.5 Flash 2603", 262144],
        ["step-3.5-flash", "Step 3.5 Flash", 262144],
      ],
      apiFormat: "openai_chat",
    },
  ),
  codexPreset(VENDORS.stepfunEn, {
    provider: "stepfun_en",
    catalog: [
      ["step-3.7-flash", "Step 3.7 Flash", 262144],
      ["step-3.5-flash-2603", "Step 3.5 Flash 2603", 262144],
      ["step-3.5-flash", "Step 3.5 Flash", 262144],
    ],
    apiFormat: "openai_chat",
  }),
  codexPreset(VENDORS.modelscope, {
    provider: "modelscope",
    catalog: [["ZhipuAI/GLM-5.1", "ZhipuAI / GLM-5.1", 200000]],
    apiKeyUrl: "https://modelscope.cn/my/myaccesstoken",
    apiFormat: "openai_chat",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  // 美团 LongCat 官方 Codex 文档用 wire_api=responses 对自家 base_url，原生 Responses，无需路由接管转换
  // 无官方 catalog：合成 MiMo 式（shell_command 编辑、不发 freeform apply_patch）。
  // 注：LongCat 的 /responses 工具类型契约文档化程度最低，建议真机冒烟一次
  codexPreset(VENDORS.longcat, {
    provider: "longcat",
    catalog: [["LongCat-2.0", "LongCat 2.0", 1048576]],
    apiFormat: "openai_responses",
  }),
  // MiniMax 官方 API 参考已列 /v1/responses 为正式端点（CN/intl 双区，POST /v1/responses），原生 Responses，无需路由接管转换
  // 官方 Codex catalog（platform.minimaxi.com/docs/token-plan/codex-cli）：
  // shell_command 编辑、并行工具、文本+图像，不声明 freeform apply_patch
  codexPreset(VENDORS.minimax, {
    provider: "minimax",
    catalog: [
      {
        model: "MiniMax-M3",
        displayName: "MiniMax-M3",
        contextWindow: 1000000,
        supportsParallelToolCalls: true,
        inputModalities: ["text", "image"],
        baseInstructions:
          "You are Codex, a coding agent based on MiniMax-M3. You and the user share the same workspace and collaborate to achieve the user's goals.",
      },
    ],
    apiFormat: "openai_responses",
  }),
  // MiniMax 官方 API 参考已列 /v1/responses 为正式端点（CN/intl 双区，POST /v1/responses），原生 Responses，无需路由接管转换
  // 官方 Codex catalog（platform.minimax.io/docs/token-plan/codex）：
  // shell_command 编辑、并行工具、文本+图像，不声明 freeform apply_patch
  codexPreset(VENDORS.minimaxEn, {
    provider: "minimax_en",
    catalog: [
      {
        model: "MiniMax-M3",
        displayName: "MiniMax-M3",
        contextWindow: 1000000,
        supportsParallelToolCalls: true,
        inputModalities: ["text", "image"],
        baseInstructions:
          "You are Codex, a coding agent based on MiniMax-M3. You and the user share the same workspace and collaborate to achieve the user's goals.",
      },
    ],
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.bailing, {
    provider: "bailing",
    baseUrl: "https://api.tbox.cn/api/llm/v1",
    catalog: [["Ling-2.6-1T", "Ling-2.6-1T", 262144]],
    apiKeyUrl: "https://ling.tbox.cn/open",
    apiFormat: "openai_chat",
  }),
  // 小米 MiMo 官方 Codex 文档已声明原生支持 Responses API（wire_api=responses 对自家 base_url），无需路由接管转换
  // 官方 Codex catalog（mimo.mi.com/.../codex-configuration）：
  // shell_command 编辑、不声明 freeform apply_patch
  codexPreset(VENDORS.xiaomiMimo, {
    provider: "xiaomi_mimo",
    catalog: [
      {
        model: "mimo-v2.5-pro",
        displayName: "MiMo V2.5 Pro",
        contextWindow: 1048576,
        inputModalities: ["text"],
        baseInstructions:
          "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
      },
      {
        model: "mimo-v2.5",
        displayName: "MiMo V2.5",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        baseInstructions:
          "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
      },
    ],
    apiFormat: "openai_responses",
  }),
  // 小米 MiMo 官方 Codex 文档已声明原生支持 Responses API（wire_api=responses 对自家 base_url），无需路由接管转换
  // 官方 Codex catalog（mimo.mi.com/.../codex-configuration）：
  // shell_command 编辑、不声明 freeform apply_patch
  codexPreset(VENDORS.xiaomiMimoTokenPlanChina, {
    provider: "xiaomi_mimo_token_plan",
    catalog: [
      {
        model: "mimo-v2.5-pro",
        displayName: "MiMo V2.5 Pro",
        contextWindow: 1048576,
        inputModalities: ["text"],
        baseInstructions:
          "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
      },
      {
        model: "mimo-v2.5",
        displayName: "MiMo V2.5",
        contextWindow: 1048576,
        inputModalities: ["text", "image"],
        baseInstructions:
          "You are MiMo, an AI assistant developed by Xiaomi. Today's date: {date} {week}. Your knowledge cutoff date is December 2024.",
      },
    ],
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.siliconflow, {
    provider: "siliconflow",
    catalog: [["Pro/MiniMaxAI/MiniMax-M2.7", "Pro / MiniMax M2.7", 200000]],
    apiFormat: "openai_chat",
  }),
  codexPreset(VENDORS.siliconflowEn, {
    provider: "siliconflow_en",
    catalog: [["MiniMaxAI/MiniMax-M2.7", "MiniMax M2.7", 200000]],
    apiFormat: "openai_chat",
  }),
  codexPreset(VENDORS.novitaAi, {
    provider: "novita",
    baseUrl: "https://api.novita.ai/openai/v1",
    catalog: [["zai-org/glm-5.1", "GLM-5.1", 202800]],
    apiFormat: "openai_chat",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  codexPreset(VENDORS.nvidia, {
    provider: "nvidia",
    catalog: [["moonshotai/kimi-k2.5", "Kimi K2.5", 262144]],
    apiFormat: "openai_chat",
    codexChatReasoning: thinkingWithoutEffort(),
  }),
  codexPreset(VENDORS.opencodeGo, {
    provider: "opencode_go",
    catalog: [
      ["glm-5.2", "GLM 5.2", 204800],
      ["glm-5.1", "GLM 5.1", 204800],
      ["kimi-k2.7-code", "Kimi K2.7 Code", 262144],
      { model: "deepseek-v4-pro", displayName: "DeepSeek V4 Pro" },
      { model: "deepseek-v4-flash", displayName: "DeepSeek V4 Flash" },
      ["mimo-v2.5-pro", "MiMo V2.5 Pro", 1048576],
    ],
    apiFormat: "openai_chat",
  }),
  codexPreset(VENDORS.aihubmix, {
    provider: "aihubmix",
    endpointCandidates: [
      "https://aihubmix.com/v1",
      "https://api.aihubmix.com/v1",
    ],
  }),
  codexPreset(VENDORS.cherryin, {
    provider: "cherryin",
    model: "openai/gpt-5.5",
  }),
  codexPreset(VENDORS.dmxapi, { provider: "dmxapi" }),
  codexPreset(VENDORS.packycode, {
    provider: "packycode",
    endpointCandidates: [
      "https://www.packyapi.com/v1",
      "https://api-slb.packyapi.com/v1",
    ],
  }),
  codexPreset(VENDORS.apikeyFun, {
    provider: "APIKEY.FUN",
    reviewModel: true,
    endpointCandidates: [
      "https://api.apikey.fun/v1",
      "https://slb.apikey.fun/v1",
    ],
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.apinebula, {
    provider: "APINebula",
    reviewModel: true,
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.atlascloud, {
    provider: "AtlasCloud",
    reasoningEffort: null,
    catalog: [["zai-org/glm-5.1", "GLM 5.1", 200000]],
    apiFormat: "openai_chat",
  }),
  codexPreset(VENDORS.sudocode, {
    provider: "SudoCode",
    reviewModel: true,
    model: "gpt-5.6-sol",
    apiFormat: "openai_responses",
  }),
  codexPreset(VENDORS.claudecn, {
    provider: "claudecn",
    endpointCandidates: null,
  }),
  codexPreset(VENDORS.runapi, { provider: "runapi", endpointCandidates: null }),
  codexPreset(VENDORS.relaxycode, {
    provider: "relaxycode",
    endpointCandidates: null,
  }),
  codexPreset(VENDORS.cubence, {
    provider: "cubence",
    endpointCandidates: [
      "https://api.cubence.com/v1",
      "https://api-cf.cubence.com/v1",
      "https://api-dmit.cubence.com/v1",
      "https://api-bwg.cubence.com/v1",
    ],
  }),
  codexPreset(VENDORS.aigocode, {
    provider: "aigocode",
    baseUrl: "https://api.aigocode.com",
  }),
  codexPreset(VENDORS.rightcode, {
    provider: "rightcode",
    baseUrl: "https://right.codes/codex/v1",
    endpointCandidates: null,
  }),
  codexPreset(VENDORS.aicodemirror, {
    provider: "aicodemirror",
    baseUrl: "https://api.aicodemirror.com/api/codex/backend-api/codex",
    endpointCandidates: [
      "https://api.aicodemirror.com/api/codex/backend-api/codex",
      "https://api.claudecode.net.cn/api/codex/backend-api/codex",
    ],
  }),
  codexPreset(VENDORS.crazyrouter, { provider: "crazyrouter" }),
  codexPreset(VENDORS.sssaicode, {
    provider: "sssaicode",
    endpointCandidates: [
      "https://node-hk.sssaicodeapi.com/api/v1",
      "https://node-hk.sssaiapi.com/api/v1",
      "https://node-cf.sssaicodeapi.com/api/v1",
    ],
  }),
  codexPreset(VENDORS.compshare, { provider: "compshare" }),
  codexPreset(VENDORS.compshareCodingPlan, { provider: "compshare_coding" }),
  codexPreset(VENDORS.micu, { provider: "micu" }),
  codexPreset(VENDORS.etokAi, { provider: "etok" }),
  buildCodexPreset(VENDORS.eFlowcode, {
    auth: {
      OPENAI_API_KEY: "",
    },
    config: `model_provider = "custom"
model = "gpt-5.5"
model_reasoning_effort = "high"
disable_response_storage = true
personality = "pragmatic"

[model_providers.custom]
name = "E-FlowCode"
base_url = "https://e-flowcode.cc/v1"
wire_api = "responses"
requires_openai_auth = true
model_context_window = 1000000
model_auto_compact_token_limit = 9000000`,
    endpointCandidates: ["https://e-flowcode.cc/v1"],
  }),
  buildCodexPreset(VENDORS.pipellm, {
    auth: {
      OPENAI_API_KEY: "",
    },
    config: `model_provider = "custom"
model = "gpt-5.5"
model_reasoning_effort = "medium"
disable_response_storage = true

[model_providers.custom]
name = "PIPELLM"
wire_api = "responses"
requires_openai_auth = true
base_url = "https://cc-api.pipellm.ai/v1"`,
    endpointCandidates: ["https://cc-api.pipellm.ai/v1"],
  }),
  codexPreset(VENDORS.openrouter, {
    provider: "openrouter",
    endpointCandidates: null,
    iconColor: "#6566F1",
  }),
  codexPreset(VENDORS.therouter, {
    provider: "therouter",
    model: "openai/gpt-5.3-codex",
  }),
];
