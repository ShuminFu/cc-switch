import {
  resolvePresets,
  type PresetSpec,
  type VendorPresetBase,
} from "./presets/resolve";

/**
 * Gemini 预设供应商的视觉主题配置
 */
export interface GeminiPresetTheme {
  /** 图标类型：'gemini' | 'generic' */
  icon?: "gemini" | "generic";
  /** 背景色（选中状态），支持 hex 颜色 */
  backgroundColor?: string;
  /** 文字色（选中状态），支持 hex 颜色 */
  textColor?: string;
}

/** Vendor metadata (name, URLs, partner flags, icon, ...) comes from VendorPresetBase. */
export interface GeminiProviderPreset extends Omit<VendorPresetBase, "theme"> {
  settingsConfig: object;
  baseURL?: string;
  model?: string;
  description?: string;
  theme?: GeminiPresetTheme;
}

/** `settingsConfig` for a Gemini-compatible endpoint. */
function geminiSettings(baseUrl: string, model: string) {
  return { env: { GOOGLE_GEMINI_BASE_URL: baseUrl, GEMINI_MODEL: model } };
}

const geminiProviderPresetsSpecs: PresetSpec<GeminiProviderPreset>[] = [
  {
    vendorId: "google-official",
    settingsConfig: { env: {} },
    description: "Google 官方 Gemini API (OAuth)",
  },
  {
    vendorId: "shengsuanyun",
    settingsConfig: geminiSettings(
      "https://router.shengsuanyun.com/api",
      "google/gemini-3.5-flash",
    ),
    baseURL: "https://router.shengsuanyun.com/api",
    model: "google/gemini-3.5-flash",
    description: "Shengsuanyun",
  },
  {
    vendorId: "unity2-ai",
    settingsConfig: geminiSettings("https://api.unity2.ai", "gemini-3.1-pro"),
    baseURL: "https://api.unity2.ai",
    model: "gemini-3.1-pro",
    description: "Unity2.ai",
  },
  {
    vendorId: "subrouter",
    settingsConfig: geminiSettings(
      "https://subrouter.ai/v1beta",
      "gemini-3.5-flash",
    ),
    baseURL: "https://subrouter.ai/v1beta",
    model: "gemini-3.5-flash",
    description: "SubRouter",
    endpointCandidates: ["https://subrouter.ai/v1beta"],
  },
  {
    vendorId: "qiniu",
    settingsConfig: geminiSettings(
      "https://api.qnaigc.com/bypass/vertex",
      "gemini-3.1-pro-preview",
    ),
    baseURL: "https://api.qnaigc.com/bypass/vertex",
    model: "gemini-3.1-pro-preview",
    description: "Qiniu",
    endpointCandidates: [
      "https://api.qnaigc.com/bypass/vertex",
      "https://api.modelink.ai/bypass/vertex",
    ],
  },
  {
    vendorId: "code0",
    settingsConfig: geminiSettings(
      "https://code0.ai",
      "gemini-3.1-pro-preview",
    ),
    baseURL: "https://code0.ai",
    model: "gemini-3.1-pro-preview",
    description: "Code0",
  },
  {
    vendorId: "packycode",
    settingsConfig: geminiSettings(
      "https://www.packyapi.com",
      "gemini-3.5-flash",
    ),
    baseURL: "https://www.packyapi.com",
    model: "gemini-3.5-flash",
    description: "PackyCode",
    endpointCandidates: [
      "https://api-slb.packyapi.com",
      "https://www.packyapi.com",
    ],
  },
  {
    vendorId: "apikey-fun",
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.apikey.fun",
        GEMINI_API_KEY: "",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://api.apikey.fun",
    model: "gemini-3.5-flash",
    description: "APIKEY.FUN",
  },
  {
    vendorId: "apinebula",
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://apinebula.com",
        GEMINI_API_KEY: "",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://apinebula.com",
    model: "gemini-3.5-flash",
    description: "APINebula",
  },
  {
    vendorId: "cubence",
    settingsConfig: geminiSettings(
      "https://api.cubence.com",
      "gemini-3.5-flash",
    ),
    baseURL: "https://api.cubence.com",
    model: "gemini-3.5-flash",
    description: "Cubence",
    endpointCandidates: [
      "https://api.cubence.com/v1",
      "https://api-cf.cubence.com/v1",
      "https://api-dmit.cubence.com/v1",
      "https://api-bwg.cubence.com/v1",
    ],
  },
  {
    vendorId: "aigocode",
    settingsConfig: geminiSettings(
      "https://api.aigocode.com",
      "gemini-3.5-flash",
    ),
    baseURL: "https://api.aigocode.com",
    model: "gemini-3.5-flash",
    description: "AIGoCode",
  },
  {
    vendorId: "aicodemirror",
    settingsConfig: geminiSettings(
      "https://api.aicodemirror.com/api/gemini",
      "gemini-3.5-flash",
    ),
    baseURL: "https://api.aicodemirror.com/api/gemini",
    model: "gemini-3.5-flash",
    description: "AICodeMirror",
    endpointCandidates: [
      "https://api.aicodemirror.com/api/gemini",
      "https://api.claudecode.net.cn/api/gemini",
    ],
  },
  {
    vendorId: "crazyrouter",
    settingsConfig: geminiSettings(
      "https://cn.crazyrouter.com",
      "gemini-3.5-flash",
    ),
    baseURL: "https://cn.crazyrouter.com",
    model: "gemini-3.5-flash",
    description: "CrazyRouter",
  },
  {
    vendorId: "sssaicode",
    settingsConfig: geminiSettings(
      "https://node-hk.sssaicodeapi.com/api",
      "gemini-3.5-flash",
    ),
    baseURL: "https://node-hk.sssaicodeapi.com/api",
    model: "gemini-3.5-flash",
    description: "SSSAiCode",
  },
  {
    vendorId: "etok-ai",
    settingsConfig: geminiSettings(
      "https://api.etok.ai/v1beta",
      "gemini-3.5-flash",
    ),
    baseURL: "https://api.etok.ai/v1beta",
    model: "gemini-3.5-flash",
    description: "ETok",
    endpointCandidates: ["https://api.etok.ai/v1beta"],
  },
  {
    vendorId: "e-flowcode",
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://e-flowcode.cc",
        GEMINI_API_KEY: "",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
      config: {
        general: {
          previewFeatures: true,
          sessionRetention: {
            enabled: true,
            maxAge: "30d",
            warningAcknowledged: true,
          },
        },
        mcpServers: {},
        security: { auth: { selectedType: "gemini-api-key" } },
      },
    },
    baseURL: "https://e-flowcode.cc",
    model: "gemini-3.5-flash",
    description: "E-FlowCode",
  },
  {
    vendorId: "cherryin",
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://open.cherryin.net",
        GEMINI_API_KEY: "",
        GEMINI_MODEL: "google/gemini-3.5-flash",
      },
    },
    baseURL: "https://open.cherryin.net",
    model: "google/gemini-3.5-flash",
    description: "CherryIN",
  },
  {
    vendorId: "openrouter",
    settingsConfig: geminiSettings(
      "https://openrouter.ai/api",
      "gemini-3.5-flash",
    ),
    baseURL: "https://openrouter.ai/api",
    model: "gemini-3.5-flash",
    description: "OpenRouter",
  },
  {
    vendorId: "therouter",
    settingsConfig: geminiSettings(
      "https://api.therouter.ai",
      "gemini-3.5-flash",
    ),
    baseURL: "https://api.therouter.ai",
    model: "gemini-3.5-flash",
    description: "TheRouter",
  },
  {
    vendorId: "custom",
    settingsConfig: geminiSettings("", "gemini-3.5-flash"),
    model: "gemini-3.5-flash",
    description: "自定义 Gemini API 端点",
  },
];

export const geminiProviderPresets: GeminiProviderPreset[] = resolvePresets(
  "gemini",
  geminiProviderPresetsSpecs,
);

export function getGeminiPresetByName(
  name: string,
): GeminiProviderPreset | undefined {
  return geminiProviderPresets.find((preset) => preset.name === name);
}

export function getGeminiPresetByUrl(
  url: string,
): GeminiProviderPreset | undefined {
  if (!url) return undefined;
  return geminiProviderPresets.find(
    (preset) =>
      preset.baseURL &&
      url.toLowerCase().includes(preset.baseURL.toLowerCase()),
  );
}
