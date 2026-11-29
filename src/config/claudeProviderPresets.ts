/**
 * 预设供应商配置模板
 */
import {
  resolvePresets,
  type PresetSpec,
  type VendorPresetBase,
} from "./presets/resolve";

export type { PresetTheme } from "./presets/vendors";

export interface TemplateValueConfig {
  label: string;
  placeholder: string;
  defaultValue?: string;
  editorValue: string;
}

/** Vendor metadata (name, URLs, partner flags, icon, ...) comes from VendorPresetBase. */
export interface ProviderPreset extends VendorPresetBase {
  settingsConfig: object;
  // 新增：指定该预设所使用的 API Key 字段名（默认 ANTHROPIC_AUTH_TOKEN）
  apiKeyField?: "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";
  // 新增：模板变量定义，用于动态替换配置中的值
  templateValues?: Record<string, TemplateValueConfig>; // editorValue 存储编辑器中的实时输入值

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

/** Model ids for the four Claude Code model slots. */
interface AnthropicModels {
  model: string;
  haiku: string;
  sonnet: string;
  opus: string;
}

/**
 * `settingsConfig` for an Anthropic-compatible endpoint. `models` is either
 * one model id used for every slot, or one id per slot.
 */
function anthropicSettings(baseUrl: string, models?: string | AnthropicModels) {
  const m =
    typeof models === "string"
      ? { model: models, haiku: models, sonnet: models, opus: models }
      : models;
  return {
    env: {
      ANTHROPIC_BASE_URL: baseUrl,
      ANTHROPIC_AUTH_TOKEN: "",
      ...(m && {
        ANTHROPIC_MODEL: m.model,
        ANTHROPIC_DEFAULT_HAIKU_MODEL: m.haiku,
        ANTHROPIC_DEFAULT_SONNET_MODEL: m.sonnet,
        ANTHROPIC_DEFAULT_OPUS_MODEL: m.opus,
      }),
    },
  };
}

const providerPresetsSpecs: PresetSpec<ProviderPreset>[] = [
  {
    vendorId: "claude-official",
    settingsConfig: { env: {} },
  },
  {
    vendorId: "shengsuanyun",
    settingsConfig: anthropicSettings("https://router.shengsuanyun.com/api", {
      model: "anthropic/claude-sonnet-5",
      haiku: "anthropic/claude-haiku-4.5",
      sonnet: "anthropic/claude-sonnet-5",
      opus: "anthropic/claude-opus-4.8",
    }),
  },
  {
    vendorId: "patewayai",
    apiKeyField: "ANTHROPIC_API_KEY",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.pateway.ai",
        ANTHROPIC_API_KEY: "",
      },
    },
  },
  {
    vendorId: "volcengine-agentplan",
    settingsConfig: anthropicSettings(
      "https://ark.cn-beijing.volces.com/api/coding",
      "ark-code-latest",
    ),
  },
  {
    vendorId: "byteplus",
    settingsConfig: anthropicSettings(
      "https://ark.ap-southeast.bytepluses.com/api/coding",
      "ark-code-latest",
    ),
  },
  {
    vendorId: "doubaoseed",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://ark.cn-beijing.volces.com/api/compatible",
        ANTHROPIC_AUTH_TOKEN: "",
        API_TIMEOUT_MS: "3000000",
        ANTHROPIC_MODEL: "doubao-seed-2-1-pro-260628",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "doubao-seed-2-1-pro-260628",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "doubao-seed-2-1-pro-260628",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "doubao-seed-2-1-pro-260628",
      },
    },
  },
  {
    vendorId: "ccsub",
    settingsConfig: anthropicSettings("https://www.ccsub.net"),
  },
  {
    vendorId: "subrouter",
    settingsConfig: anthropicSettings("https://subrouter.ai"),
  },
  {
    vendorId: "unity2-ai",
    settingsConfig: anthropicSettings("https://api.unity2.ai"),
  },
  {
    vendorId: "qiniu",
    settingsConfig: anthropicSettings("https://api.qnaigc.com"),
    endpointCandidates: ["https://api.qnaigc.com", "https://api.modelink.ai"],
  },
  {
    vendorId: "fennoai",
    settingsConfig: anthropicSettings("https://api.fenno.ai"),
  },
  {
    vendorId: "zetaapi",
    settingsConfig: anthropicSettings("https://api.zetaapi.ai"),
  },
  {
    vendorId: "teamorouter",
    settingsConfig: anthropicSettings("https://api.teamorouter.com"),
  },
  {
    vendorId: "amux",
    settingsConfig: anthropicSettings("https://api.amux.ai"),
  },
  {
    vendorId: "gemini-native",
    apiKeyField: "ANTHROPIC_API_KEY",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://generativelanguage.googleapis.com",
        ANTHROPIC_API_KEY: "",
        ANTHROPIC_MODEL: "gemini-3.5-flash",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "gemini-3.5-flash",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "gemini-3.5-flash",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "gemini-3.5-flash",
      },
    },
    apiFormat: "gemini_native",
  },
  {
    vendorId: "deepseek",
    settingsConfig: anthropicSettings("https://api.deepseek.com/anthropic", {
      model: "deepseek-v4-pro",
      haiku: "deepseek-v4-flash",
      sonnet: "deepseek-v4-pro",
      opus: "deepseek-v4-pro",
    }),
    // Anthropic 兼容层挂在 /anthropic 子路径；/models 是根上独立端点
    modelsUrl: "https://api.deepseek.com/models",
    apiKeyUrl: undefined,
  },
  {
    vendorId: "opencode-go",
    settingsConfig: anthropicSettings(
      "https://opencode.ai/zen/go",
      "deepseek-v4-flash",
    ),
    apiFormat: "openai_chat",
  },
  {
    vendorId: "zhipu-glm",
    settingsConfig: anthropicSettings(
      "https://open.bigmodel.cn/api/anthropic",
      "glm-5.1",
    ),
  },
  {
    vendorId: "zhipu-glm-en",
    settingsConfig: anthropicSettings(
      "https://api.z.ai/api/anthropic",
      "glm-5.1",
    ),
  },
  {
    vendorId: "baidu-qianfan-coding-plan",
    settingsConfig: anthropicSettings(
      "https://qianfan.baidubce.com/anthropic/coding",
      "qianfan-code-latest",
    ),
  },
  {
    vendorId: "bailian",
    settingsConfig: anthropicSettings(
      "https://dashscope.aliyuncs.com/apps/anthropic",
    ),
  },
  {
    vendorId: "bailian-for-coding",
    settingsConfig: anthropicSettings(
      "https://coding.dashscope.aliyuncs.com/apps/anthropic",
    ),
  },
  {
    vendorId: "kimi",
    settingsConfig: anthropicSettings(
      "https://api.moonshot.cn/anthropic",
      "kimi-k2.7-code",
    ),
  },
  {
    vendorId: "kimi-for-coding",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.kimi.com/coding/",
        ANTHROPIC_AUTH_TOKEN: "",
        // CLAUDE_CODE_MAX_CONTEXT_TOKENS 只对非 claude- 前缀模型 id 生效，
        // 必须显式路由端点别名 kimi-for-coding（与 codex/hermes/opencode 预设一致）
        ANTHROPIC_MODEL: "kimi-for-coding",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "kimi-for-coding",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "kimi-for-coding",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "kimi-for-coding",
        // 双键钉 256K：压缩窗口=min(模型窗口,值)，与窗口同值时行为等价于不设，
        // 但显式钉住可屏蔽远程实验下发的更小压缩点；调整直接改 JSON，不出表单字段
        CLAUDE_CODE_MAX_CONTEXT_TOKENS: "262144",
        CLAUDE_CODE_AUTO_COMPACT_WINDOW: "262144",
      },
    },
  },
  {
    vendorId: "stepfun",
    settingsConfig: anthropicSettings(
      "https://api.stepfun.com/step_plan",
      "step-3.5-flash-2603",
    ),
    endpointCandidates: ["https://api.stepfun.com/step_plan"],
  },
  {
    vendorId: "stepfun-en",
    settingsConfig: anthropicSettings(
      "https://api.stepfun.ai/step_plan",
      "step-3.5-flash-2603",
    ),
  },
  {
    vendorId: "modelscope",
    settingsConfig: anthropicSettings(
      "https://api-inference.modelscope.cn",
      "ZhipuAI/GLM-5.1",
    ),
  },
  {
    vendorId: "kat-coder",
    settingsConfig: anthropicSettings(
      "https://vanchin.streamlake.ai/api/gateway/v1/endpoints/${ENDPOINT_ID}/claude-code-proxy",
      {
        model: "KAT-Coder-Pro V1",
        haiku: "KAT-Coder-Air V1",
        sonnet: "KAT-Coder-Pro V1",
        opus: "KAT-Coder-Pro V1",
      },
    ),
    templateValues: {
      ENDPOINT_ID: {
        label: "Vanchin Endpoint ID",
        placeholder: "ep-xxx-xxx",
        defaultValue: "",
        editorValue: "",
      },
    },
  },
  {
    vendorId: "longcat",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.longcat.chat/anthropic",
        ANTHROPIC_AUTH_TOKEN: "",
        ANTHROPIC_MODEL: "LongCat-2.0",
        ANTHROPIC_SMALL_FAST_MODEL: "LongCat-2.0",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "LongCat-2.0",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "LongCat-2.0",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "LongCat-2.0",
        CLAUDE_CODE_MAX_OUTPUT_TOKENS: "131072",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
      },
    },
  },
  {
    vendorId: "minimax",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.minimaxi.com/anthropic",
        ANTHROPIC_AUTH_TOKEN: "",
        API_TIMEOUT_MS: "3000000",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
        ANTHROPIC_MODEL: "MiniMax-M2.7",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "MiniMax-M2.7",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "MiniMax-M2.7",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "MiniMax-M2.7",
      },
    },
  },
  {
    vendorId: "minimax-en",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.minimax.io/anthropic",
        ANTHROPIC_AUTH_TOKEN: "",
        API_TIMEOUT_MS: "3000000",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1,
        ANTHROPIC_MODEL: "MiniMax-M2.7",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "MiniMax-M2.7",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "MiniMax-M2.7",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "MiniMax-M2.7",
      },
    },
  },
  {
    vendorId: "bailing",
    settingsConfig: anthropicSettings(
      "https://api.tbox.cn/api/anthropic",
      "Ling-2.5-1T",
    ),
  },
  {
    vendorId: "aihubmix",
    // 说明：该供应商使用 ANTHROPIC_API_KEY（而非 ANTHROPIC_AUTH_TOKEN）
    apiKeyField: "ANTHROPIC_API_KEY",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://aihubmix.com",
        ANTHROPIC_API_KEY: "",
      },
    },
    // 请求地址候选（用于地址管理/测速），用户可自行选择/覆盖
    endpointCandidates: ["https://aihubmix.com", "https://api.aihubmix.com"],
  },
  {
    vendorId: "cherryin",
    settingsConfig: anthropicSettings("https://open.cherryin.net", {
      model: "anthropic/claude-sonnet-5",
      haiku: "anthropic/claude-haiku-4.5",
      sonnet: "anthropic/claude-sonnet-5",
      opus: "anthropic/claude-opus-4.8",
    }),
  },
  {
    vendorId: "siliconflow",
    settingsConfig: anthropicSettings(
      "https://api.siliconflow.cn",
      "Pro/MiniMaxAI/MiniMax-M2.7",
    ),
  },
  {
    vendorId: "siliconflow-en",
    settingsConfig: anthropicSettings(
      "https://api.siliconflow.com",
      "MiniMaxAI/MiniMax-M2.7",
    ),
  },
  {
    vendorId: "dmxapi",
    settingsConfig: anthropicSettings("https://www.dmxapi.cn"),
    // 请求地址候选（用于地址管理/测速），用户可自行选择/覆盖
    endpointCandidates: ["https://www.dmxapi.cn", "https://api.dmxapi.cn"],
  },
  {
    vendorId: "packycode",
    settingsConfig: anthropicSettings("https://www.packyapi.com"),
    // 请求地址候选（用于地址管理/测速）
    endpointCandidates: [
      "https://www.packyapi.com",
      "https://api-slb.packyapi.com",
    ],
  },
  {
    vendorId: "apikey-fun",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.apikey.fun",
        ANTHROPIC_AUTH_TOKEN: "",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
      },
    },
  },
  {
    vendorId: "apinebula",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://apinebula.com",
        ANTHROPIC_AUTH_TOKEN: "",
        CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
      },
    },
  },
  {
    vendorId: "atlascloud",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.atlascloud.ai",
        ANTHROPIC_AUTH_TOKEN: "",
        ANTHROPIC_MODEL: "zai-org/glm-5.1",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "zai-org/glm-5.1",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "zai-org/glm-5.1",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "zai-org/glm-5.1",
        CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS: "1",
      },
    },
    endpointCandidates: ["https://api.atlascloud.ai"],
  },
  {
    vendorId: "sudocode",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.sudocode.chat",
        ANTHROPIC_AUTH_TOKEN: "",
        API_TIMEOUT_MS: "300000",
      },
    },
    endpointCandidates: ["https://api.sudocode.chat"],
  },
  {
    vendorId: "claudeapi",
    settingsConfig: anthropicSettings("https://gw.claudeapi.com"),
  },
  {
    vendorId: "code0",
    settingsConfig: anthropicSettings("https://code0.ai"),
  },
  {
    vendorId: "nekocode",
    settingsConfig: anthropicSettings("https://nekocode.ai"),
  },
  {
    vendorId: "claudecn",
    settingsConfig: anthropicSettings("https://claudecn.top"),
  },
  {
    vendorId: "runapi",
    settingsConfig: anthropicSettings("https://runapi.co"),
  },
  {
    vendorId: "relaxycode",
    settingsConfig: anthropicSettings("https://www.relaxycode.com"),
  },
  {
    vendorId: "cubence",
    settingsConfig: anthropicSettings("https://api.cubence.com"),
    endpointCandidates: [
      "https://api.cubence.com",
      "https://api-cf.cubence.com",
      "https://api-dmit.cubence.com",
      "https://api-bwg.cubence.com",
    ],
  },
  {
    vendorId: "aigocode",
    settingsConfig: anthropicSettings("https://api.aigocode.com"),
  },
  {
    vendorId: "rightcode",
    settingsConfig: anthropicSettings("https://www.right.codes/claude"),
  },
  {
    vendorId: "aicodemirror",
    settingsConfig: anthropicSettings(
      "https://api.aicodemirror.com/api/claudecode",
    ),
    endpointCandidates: [
      "https://api.aicodemirror.com/api/claudecode",
      "https://api.claudecode.net.cn/api/claudecode",
    ],
  },
  {
    vendorId: "crazyrouter",
    settingsConfig: anthropicSettings("https://cn.crazyrouter.com"),
  },
  {
    vendorId: "sssaicode",
    settingsConfig: anthropicSettings("https://node-hk.sssaicodeapi.com/api"),
  },
  {
    vendorId: "compshare",
    settingsConfig: anthropicSettings("https://api.modelverse.cn"),
  },
  {
    vendorId: "compshare-coding-plan",
    settingsConfig: anthropicSettings("https://cp.compshare.cn"),
  },
  {
    vendorId: "micu",
    settingsConfig: anthropicSettings("https://www.micuapi.ai"),
    endpointCandidates: ["https://www.micuapi.ai"],
  },
  {
    vendorId: "etok-ai",
    settingsConfig: anthropicSettings("https://api.etok.ai"),
  },
  {
    vendorId: "e-flowcode",
    settingsConfig: {
      effortLevel: "high",
      env: {
        ANTHROPIC_AUTH_TOKEN: "",
        ANTHROPIC_BASE_URL: "https://e-flowcode.cc",
      },
      enabledPlugins: { "superpowers@superpowers-marketplace": true },
      includeCoAuthoredBy: false,
      ENABLE_TOOL_SEARCH: true,
      skipWebFetchPreflight: true,
    },
  },
  {
    vendorId: "openrouter",
    settingsConfig: anthropicSettings("https://openrouter.ai/api", {
      model: "anthropic/claude-sonnet-5",
      haiku: "anthropic/claude-haiku-4.5",
      sonnet: "anthropic/claude-sonnet-5",
      opus: "anthropic/claude-opus-4.8",
    }),
  },
  {
    vendorId: "therouter",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.therouter.ai",
        ANTHROPIC_AUTH_TOKEN: "",
        ANTHROPIC_API_KEY: "",
        ANTHROPIC_MODEL: "anthropic/claude-sonnet-5",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "anthropic/claude-haiku-4.5",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "anthropic/claude-sonnet-5",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "anthropic/claude-opus-4.8",
      },
    },
  },
  {
    vendorId: "novita-ai",
    settingsConfig: anthropicSettings(
      "https://api.novita.ai/anthropic",
      "zai-org/glm-5.1",
    ),
    endpointCandidates: ["https://api.novita.ai/anthropic"],
  },
  {
    vendorId: "github-copilot",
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
  },
  {
    vendorId: "codex",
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
  },
  {
    vendorId: "nvidia",
    settingsConfig: anthropicSettings(
      "https://integrate.api.nvidia.com",
      "moonshotai/kimi-k2.5",
    ),
    apiFormat: "openai_chat",
  },
  {
    vendorId: "pipellm",
    settingsConfig: {
      env: {
        ANTHROPIC_BASE_URL: "https://cc-api.pipellm.ai",
        ANTHROPIC_AUTH_TOKEN: "",
        ANTHROPIC_MODEL: "claude-opus-4-8",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-haiku-4-5-20251001",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-5",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-opus-4-8",
      },
      includeCoAuthoredBy: false,
    },
  },
  {
    vendorId: "xiaomi-mimo",
    settingsConfig: anthropicSettings(
      "https://api.xiaomimimo.com/anthropic",
      "mimo-v2.5-pro",
    ),
  },
  {
    vendorId: "xiaomi-mimo-token-plan-china",
    settingsConfig: anthropicSettings(
      "https://token-plan-cn.xiaomimimo.com/anthropic",
      "mimo-v2.5-pro",
    ),
  },
  {
    vendorId: "aws-bedrock-aksk",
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
  },
  {
    vendorId: "aws-bedrock-api-key",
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
    templateValues: {
      AWS_REGION: {
        label: "AWS Region",
        placeholder: "us-west-2",
        editorValue: "us-west-2",
      },
    },
  },
];

export const providerPresets: ProviderPreset[] = resolvePresets(
  "claude",
  providerPresetsSpecs,
);
