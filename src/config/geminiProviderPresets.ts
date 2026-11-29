import type { ProviderCategory } from "@/types";
import { buildGeminiPreset, VENDORS } from "./vendors";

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
  buildGeminiPreset(VENDORS.shengsuanyun, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://router.shengsuanyun.com/api",
        GEMINI_MODEL: "google/gemini-3.5-flash",
      },
    },
    baseURL: "https://router.shengsuanyun.com/api",
    model: "google/gemini-3.5-flash",
    description: "Shengsuanyun",
  }),
  buildGeminiPreset(VENDORS.unity2Ai, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.unity2.ai",
        GEMINI_MODEL: "gemini-3.1-pro",
      },
    },
    baseURL: "https://api.unity2.ai",
    model: "gemini-3.1-pro",
    description: "Unity2.ai",
  }),
  buildGeminiPreset(VENDORS.subrouter, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://subrouter.ai/v1beta",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://subrouter.ai/v1beta",
    model: "gemini-3.5-flash",
    description: "SubRouter",
    endpointCandidates: ["https://subrouter.ai/v1beta"],
  }),
  buildGeminiPreset(VENDORS.qiniu, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.qnaigc.com/bypass/vertex",
        GEMINI_MODEL: "gemini-3.1-pro-preview",
      },
    },
    baseURL: "https://api.qnaigc.com/bypass/vertex",
    model: "gemini-3.1-pro-preview",
    description: "Qiniu",
    endpointCandidates: [
      "https://api.qnaigc.com/bypass/vertex",
      "https://api.modelink.ai/bypass/vertex",
    ],
  }),
  buildGeminiPreset(VENDORS.code0, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://code0.ai",
        GEMINI_MODEL: "gemini-3.1-pro-preview",
      },
    },
    baseURL: "https://code0.ai",
    model: "gemini-3.1-pro-preview",
    description: "Code0",
  }),
  buildGeminiPreset(VENDORS.packycode, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://www.packyapi.com",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://www.packyapi.com",
    model: "gemini-3.5-flash",
    description: "PackyCode",
    endpointCandidates: [
      "https://api-slb.packyapi.com",
      "https://www.packyapi.com",
    ],
  }),
  buildGeminiPreset(VENDORS.apikeyFun, {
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
    endpointCandidates: ["https://api.apikey.fun", "https://slb.apikey.fun"],
  }),
  buildGeminiPreset(VENDORS.apinebula, {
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
    endpointCandidates: ["https://apinebula.com"],
  }),
  buildGeminiPreset(VENDORS.cubence, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.cubence.com",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://api.cubence.com",
    model: "gemini-3.5-flash",
    description: "Cubence",
    endpointCandidates: [
      "https://api.cubence.com/v1",
      "https://api-cf.cubence.com/v1",
      "https://api-dmit.cubence.com/v1",
      "https://api-bwg.cubence.com/v1",
    ],
  }),
  buildGeminiPreset(VENDORS.aigocode, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.aigocode.com",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://api.aigocode.com",
    model: "gemini-3.5-flash",
    description: "AIGoCode",
    endpointCandidates: ["https://api.aigocode.com"],
  }),
  buildGeminiPreset(VENDORS.aicodemirror, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.aicodemirror.com/api/gemini",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://api.aicodemirror.com/api/gemini",
    model: "gemini-3.5-flash",
    description: "AICodeMirror",
    category: "third_party",
    endpointCandidates: [
      "https://api.aicodemirror.com/api/gemini",
      "https://api.claudecode.net.cn/api/gemini",
    ],
  }),
  buildGeminiPreset(VENDORS.crazyrouter, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://cn.crazyrouter.com",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://cn.crazyrouter.com",
    model: "gemini-3.5-flash",
    description: "CrazyRouter",
    category: "third_party",
    endpointCandidates: ["https://cn.crazyrouter.com"],
  }),
  buildGeminiPreset(VENDORS.sssaicode, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://node-hk.sssaicodeapi.com/api",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://node-hk.sssaicodeapi.com/api",
    model: "gemini-3.5-flash",
    description: "SSSAiCode",
    endpointCandidates: [
      "https://node-hk.sssaicodeapi.com/api",
      "https://node-hk.sssaiapi.com/api",
      "https://node-cf.sssaicodeapi.com/api",
    ],
  }),
  buildGeminiPreset(VENDORS.etokAi, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.etok.ai/v1beta",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://api.etok.ai/v1beta",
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
  buildGeminiPreset(VENDORS.cherryin, {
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
    endpointCandidates: ["https://open.cherryin.net"],
  }),
  buildGeminiPreset(VENDORS.openrouter, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://openrouter.ai/api",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://openrouter.ai/api",
    model: "gemini-3.5-flash",
    description: "OpenRouter",
    iconColor: "#6566F1",
  }),
  buildGeminiPreset(VENDORS.therouter, {
    settingsConfig: {
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://api.therouter.ai",
        GEMINI_MODEL: "gemini-3.5-flash",
      },
    },
    baseURL: "https://api.therouter.ai",
    model: "gemini-3.5-flash",
    description: "TheRouter",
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
