import type { ProviderCategory } from "@/types";
import {
  buildGeminiPreset,
  VENDORS,
  type AppPresetFields,
  type VendorMeta,
} from "./vendors";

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

export interface GeminiProviderPreset {
  name: string;
  nameKey?: string; // i18n key for localized display name
  websiteUrl: string;
  apiKeyUrl?: string;
  settingsConfig: object;
  baseURL?: string;
  model?: string;
  description?: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  primePartner?: boolean; // 置顶合作伙伴（顶级）：徽章显示为心形
  partnerPromotionKey?: string;
  endpointCandidates?: string[];
  theme?: GeminiPresetTheme;
  // 图标配置
  icon?: string; // 图标名称
  iconColor?: string; // 图标颜色
}

/** Fields of a Gemini CLI preset template (CCS-212). */
type GeminiPresetOptions = Omit<
  AppPresetFields<GeminiProviderPreset>,
  "settingsConfig" | "baseURL" | "model"
> & {
  baseUrl: string;
  model: string;
  /** Also write an empty `GEMINI_API_KEY` env var. */
  apiKeyEnv?: boolean;
};

/**
 * Gemini CLI provider: base URL and model in the env and on the preset; the
 * description defaults to the preset name.
 */
function geminiPreset(
  vendor: VendorMeta,
  { baseUrl, model, apiKeyEnv, ...fields }: GeminiPresetOptions,
): GeminiProviderPreset {
  return buildGeminiPreset(vendor, {
    description: fields.name ?? vendor.name,
    ...fields,
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: baseUrl,
        ...(apiKeyEnv && { GEMINI_API_KEY: "" }),
        GEMINI_MODEL: model,
      },
    },
    baseURL: baseUrl,
    model,
  });
}

export const geminiProviderPresets: GeminiProviderPreset[] = [
  {
    name: "Google Official",
    websiteUrl: "https://ai.google.dev/",
    apiKeyUrl: "https://aistudio.google.com/apikey",
    settingsConfig: {
      env: {},
    },
    description: "Google 官方 Gemini API (OAuth)",
    category: "official",
    partnerPromotionKey: "google-official",
    theme: {
      icon: "gemini",
      backgroundColor: "#4285F4",
      textColor: "#FFFFFF",
    },
    icon: "gemini",
    iconColor: "#4285F4",
  },
  geminiPreset(VENDORS.shengsuanyun, {
    baseUrl: "https://router.shengsuanyun.com/api",
    model: "google/gemini-3.5-flash",
  }),
  geminiPreset(VENDORS.unity2Ai, {
    baseUrl: "https://api.unity2.ai",
    model: "gemini-3.1-pro",
  }),
  geminiPreset(VENDORS.subrouter, {
    baseUrl: "https://subrouter.ai/v1beta",
    model: "gemini-3.5-flash",
    endpointCandidates: ["https://subrouter.ai/v1beta"],
  }),
  geminiPreset(VENDORS.qiniu, {
    baseUrl: "https://api.qnaigc.com/bypass/vertex",
    model: "gemini-3.1-pro-preview",
    endpointCandidates: [
      "https://api.qnaigc.com/bypass/vertex",
      "https://api.modelink.ai/bypass/vertex",
    ],
  }),
  geminiPreset(VENDORS.code0, {
    baseUrl: "https://code0.ai",
    model: "gemini-3.1-pro-preview",
  }),
  geminiPreset(VENDORS.packycode, {
    baseUrl: "https://www.packyapi.com",
    model: "gemini-3.5-flash",
    endpointCandidates: [
      "https://api-slb.packyapi.com",
      "https://www.packyapi.com",
    ],
  }),
  geminiPreset(VENDORS.apikeyFun, {
    baseUrl: "https://api.apikey.fun",
    model: "gemini-3.5-flash",
    apiKeyEnv: true,
    endpointCandidates: ["https://api.apikey.fun", "https://slb.apikey.fun"],
  }),
  geminiPreset(VENDORS.apinebula, {
    baseUrl: "https://apinebula.com",
    model: "gemini-3.5-flash",
    apiKeyEnv: true,
    endpointCandidates: ["https://apinebula.com"],
  }),
  geminiPreset(VENDORS.cubence, {
    baseUrl: "https://api.cubence.com",
    model: "gemini-3.5-flash",
    endpointCandidates: [
      "https://api.cubence.com/v1",
      "https://api-cf.cubence.com/v1",
      "https://api-dmit.cubence.com/v1",
      "https://api-bwg.cubence.com/v1",
    ],
  }),
  geminiPreset(VENDORS.aigocode, {
    baseUrl: "https://api.aigocode.com",
    model: "gemini-3.5-flash",
    endpointCandidates: ["https://api.aigocode.com"],
  }),
  geminiPreset(VENDORS.aicodemirror, {
    baseUrl: "https://api.aicodemirror.com/api/gemini",
    model: "gemini-3.5-flash",
    category: "third_party",
    endpointCandidates: [
      "https://api.aicodemirror.com/api/gemini",
      "https://api.claudecode.net.cn/api/gemini",
    ],
  }),
  geminiPreset(VENDORS.crazyrouter, {
    baseUrl: "https://cn.crazyrouter.com",
    model: "gemini-3.5-flash",
    category: "third_party",
    endpointCandidates: ["https://cn.crazyrouter.com"],
  }),
  geminiPreset(VENDORS.sssaicode, {
    baseUrl: "https://node-hk.sssaicodeapi.com/api",
    model: "gemini-3.5-flash",
    endpointCandidates: [
      "https://node-hk.sssaicodeapi.com/api",
      "https://node-hk.sssaiapi.com/api",
      "https://node-cf.sssaicodeapi.com/api",
    ],
  }),
  geminiPreset(VENDORS.etokAi, {
    baseUrl: "https://api.etok.ai/v1beta",
    model: "gemini-3.5-flash",
    description: "ETok",
    endpointCandidates: ["https://api.etok.ai/v1beta"],
  }),
  buildGeminiPreset(VENDORS.eFlowcode, {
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
        security: {
          auth: {
            selectedType: "gemini-api-key",
          },
        },
      },
    },
    baseURL: "https://e-flowcode.cc",
    model: "gemini-3.5-flash",
    description: "E-FlowCode",
    endpointCandidates: ["https://e-flowcode.cc"],
  }),
  geminiPreset(VENDORS.cherryin, {
    baseUrl: "https://open.cherryin.net",
    model: "google/gemini-3.5-flash",
    apiKeyEnv: true,
    endpointCandidates: ["https://open.cherryin.net"],
  }),
  geminiPreset(VENDORS.openrouter, {
    baseUrl: "https://openrouter.ai/api",
    model: "gemini-3.5-flash",
    iconColor: "#6566F1",
  }),
  geminiPreset(VENDORS.therouter, {
    baseUrl: "https://api.therouter.ai",
    model: "gemini-3.5-flash",
    endpointCandidates: ["https://api.therouter.ai"],
  }),
  {
    name: "自定义",
    websiteUrl: "",
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    model: "gemini-3.5-flash",
    description: "自定义 Gemini API 端点",
    category: "custom",
  },
];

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
