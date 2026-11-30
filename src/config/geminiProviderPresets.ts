import type { ProviderCategory } from "@/types";
import { buildPresets } from "./presetFactory";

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

export const geminiProviderPresets: GeminiProviderPreset[] =
  buildPresets<GeminiProviderPreset>("gemini", [
    [
      "google_official",
      null,
      {
        description: "Google 官方 Gemini API (OAuth)",
        theme: {
          icon: "gemini",
          backgroundColor: "#4285F4",
          textColor: "#FFFFFF",
        },
      },
    ],
    ["shengsuanyun"],
    ["unity2-ai"],
    ["subrouter"],
    [
      "qiniu",
      {
        ec: [
          "https://api.qnaigc.com/bypass/vertex",
          "https://api.modelink.ai/bypass/vertex",
        ],
      },
    ],
    ["code0"],
    [
      "packycode",
      { ec: ["https://api-slb.packyapi.com", "https://www.packyapi.com"] },
    ],
    [
      "apikey-fun",
      null,
      {
        settingsConfig: {
          env: {
            GOOGLE_GEMINI_BASE_URL: "https://api.apikey.fun",
            GEMINI_API_KEY: "",
            GEMINI_MODEL: "gemini-3.5-flash",
          },
        },
      },
    ],
    [
      "apinebula",
      null,
      {
        settingsConfig: {
          env: {
            GOOGLE_GEMINI_BASE_URL: "https://apinebula.com",
            GEMINI_API_KEY: "",
            GEMINI_MODEL: "gemini-3.5-flash",
          },
        },
      },
    ],
    [
      "cubence",
      {
        ec: [
          "https://api.cubence.com/v1",
          "https://api-cf.cubence.com/v1",
          "https://api-dmit.cubence.com/v1",
          "https://api-bwg.cubence.com/v1",
        ],
      },
    ],
    ["aigocode"],
    [
      "aicodemirror",
      {
        ec: [
          "https://api.aicodemirror.com/api/gemini",
          "https://api.claudecode.net.cn/api/gemini",
        ],
      },
    ],
    ["crazyrouter"],
    ["sssaicode"],
    ["etok-ai", null, { description: "ETok" }],
    [
      "e-flowcode",
      null,
      {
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
      },
    ],
    [
      "cherryin",
      null,
      {
        settingsConfig: {
          env: {
            GOOGLE_GEMINI_BASE_URL: "https://open.cherryin.net",
            GEMINI_API_KEY: "",
            GEMINI_MODEL: "google/gemini-3.5-flash",
          },
        },
      },
    ],
    ["openrouter"],
    ["therouter"],
    [
      "vendor",
      null,
      {
        settingsConfig: {
          env: { GOOGLE_GEMINI_BASE_URL: "", GEMINI_MODEL: "gemini-3.5-flash" },
        },
        description: "自定义 Gemini API 端点",
      },
    ],
  ]);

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
