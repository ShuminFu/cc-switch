/**
 * Vendor registry for provider presets (FE-02).
 *
 * One record per vendor with the metadata that used to be repeated in every
 * per-app preset file (`src/config/*ProviderPresets.ts`). Records are plain
 * JSON so the registry can later be served from the remote catalog (FEAT-08).
 *
 * Values here are the vendor-wide defaults; a per-app preset overrides a
 * field when that app needs something else (see `presets/resolve.ts`).
 */
import type { ProviderCategory } from "@/types";

/** Visual theme for a preset card. */
export interface PresetTheme {
  /** Icon type: 'claude' | 'codex' | 'gemini' | 'generic' */
  icon?: "claude" | "codex" | "gemini" | "generic";
  /** Background colour (selected state), Tailwind class or hex */
  backgroundColor?: string;
  /** Text colour (selected state), Tailwind class or hex */
  textColor?: string;
}

export interface PresetVendorInfo {
  /** Display name (may be overridden per app). */
  name: string;
  /** i18n key for a localized display name. */
  nameKey?: string;
  websiteUrl: string;
  /** Where users obtain an API key. */
  apiKeyUrl?: string;
  category?: ProviderCategory;
  isOfficial?: boolean;
  /** Commercial partner. */
  isPartner?: boolean;
  /** Top-tier partner (heart badge). */
  primePartner?: boolean;
  /** i18n key of the partner promotion text. */
  partnerPromotionKey?: string;
  icon?: string;
  iconColor?: string;
  /** Request URL candidates (endpoint management / speed test). */
  endpointCandidates?: string[];
  theme?: PresetTheme;
}

export interface PresetVendor extends PresetVendorInfo {
  id: string;
}

const PRESET_VENDORS = {
  "claude-official": {
    name: "Claude Official",
    websiteUrl: "https://www.anthropic.com/claude-code",
    category: "official",
    isOfficial: true,
    icon: "anthropic",
    iconColor: "#D4915D",
    theme: { icon: "claude", backgroundColor: "#D97757", textColor: "#FFFFFF" },
  },
  shengsuanyun: {
    name: "Shengsuanyun",
    nameKey: "providerForm.presets.shengsuanyun",
    websiteUrl: "https://www.shengsuanyun.com/?from=CH_4HHXMRYF",
    apiKeyUrl: "https://www.shengsuanyun.com/?from=CH_4HHXMRYF",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "shengsuanyun",
    icon: "shengsuanyun",
  },
  patewayai: {
    name: "PatewayAI",
    websiteUrl: "https://pateway.ai",
    apiKeyUrl: "https://pateway.ai/?ch=etzpm8&aff=WB6M6F67#/",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "patewayai",
    icon: "pateway",
  },
  "volcengine-agentplan": {
    name: "火山Agentplan",
    websiteUrl:
      "https://www.volcengine.com/activity/codingplan?ac=MMAP8JTTCAQ2&rc=6J6FV5N2&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://www.volcengine.com/activity/codingplan?ac=MMAP8JTTCAQ2&rc=6J6FV5N2&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    category: "cn_official",
    isPartner: true,
    partnerPromotionKey: "volcengine_agentplan",
    icon: "huoshan",
    iconColor: "#3370FF",
  },
  byteplus: {
    name: "BytePlus",
    websiteUrl:
      "https://www.byteplus.com/en/product/modelark?utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://www.byteplus.com/en/product/modelark?utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    category: "cn_official",
    isPartner: true,
    partnerPromotionKey: "byteplus",
    icon: "byteplus",
    iconColor: "#3370FF",
  },
  doubaoseed: {
    name: "DouBaoSeed",
    websiteUrl:
      "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey?apikey=%7B%7D&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey?apikey=%7B%7D&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    category: "cn_official",
    isPartner: true,
    partnerPromotionKey: "doubaoseed",
    icon: "doubao",
    iconColor: "#3370FF",
  },
  ccsub: {
    name: "CCSub",
    websiteUrl: "https://www.ccsub.net",
    apiKeyUrl: "https://www.ccsub.net/register?ref=Y6Z8DXEA",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "ccsub",
    icon: "ccsub",
  },
  subrouter: {
    name: "SubRouter",
    websiteUrl: "https://subrouter.ai",
    apiKeyUrl: "https://subrouter.ai/register?aff=l3ri",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "subrouter",
    icon: "subrouter",
  },
  "unity2-ai": {
    name: "Unity2.ai",
    websiteUrl: "https://unity2.ai",
    apiKeyUrl: "https://unity2.ai/register?source=ccs",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "unity2",
    icon: "unity2",
  },
  qiniu: {
    name: "Qiniu",
    nameKey: "providerForm.presets.qiniu",
    websiteUrl: "https://s.qiniu.com/nMvAvy",
    apiKeyUrl: "https://s.qiniu.com/nMvAvy",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "qiniu",
    icon: "qiniu",
  },
  fennoai: {
    name: "FennoAI",
    websiteUrl: "https://api.fenno.ai",
    apiKeyUrl:
      "https://api.fenno.ai/register?redirect=/purchase?tab=subscription%26group=16&aff=P9MR3D3PLCNL",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "fenno",
    icon: "fenno",
  },
  zetaapi: {
    name: "ZetaAPI",
    websiteUrl: "https://zetaapi.ai",
    apiKeyUrl: "https://zetaapi.ai/go/ccs",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "zetaapi",
    icon: "zetaapi",
  },
  teamorouter: {
    name: "TeamoRouter",
    websiteUrl: "https://teamorouter.com",
    apiKeyUrl:
      "https://teamorouter.com/?utm_source=cc_switch&utm_medium=referral&utm_campaign=ai_directory",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "teamorouter",
    icon: "teamorouter",
  },
  amux: {
    name: "Amux",
    websiteUrl: "https://amux.ai",
    apiKeyUrl: "https://amux.ai",
    category: "aggregator",
    icon: "amux",
  },
  "gemini-native": {
    name: "Gemini Native",
    websiteUrl: "https://ai.google.dev/gemini-api",
    apiKeyUrl: "https://aistudio.google.com/app/apikey",
    category: "third_party",
    icon: "gemini",
    iconColor: "#4285F4",
    endpointCandidates: ["https://generativelanguage.googleapis.com"],
  },
  deepseek: {
    name: "DeepSeek",
    websiteUrl: "https://platform.deepseek.com",
    apiKeyUrl: "https://platform.deepseek.com/api_keys",
    category: "cn_official",
    icon: "deepseek",
    iconColor: "#1E88E5",
  },
  "opencode-go": {
    name: "OpenCode Go",
    websiteUrl: "https://opencode.ai/go",
    apiKeyUrl: "https://opencode.ai/go?ref=2YTRG2NGTX",
    category: "third_party",
    partnerPromotionKey: "opencode_go",
    icon: "opencode",
    iconColor: "#211E1E",
    endpointCandidates: ["https://opencode.ai/zen/go"],
  },
  "zhipu-glm": {
    name: "Zhipu GLM",
    websiteUrl: "https://open.bigmodel.cn",
    apiKeyUrl: "https://www.bigmodel.cn/claude-code?ic=RRVJPB5SII",
    category: "cn_official",
    icon: "zhipu",
    iconColor: "#0F62FE",
  },
  "zhipu-glm-en": {
    name: "Zhipu GLM en",
    websiteUrl: "https://z.ai",
    apiKeyUrl: "https://z.ai/subscribe?ic=8JVLJQFSKB",
    category: "cn_official",
    icon: "zhipu",
    iconColor: "#0F62FE",
  },
  "baidu-qianfan-coding-plan": {
    name: "Baidu Qianfan Coding Plan",
    websiteUrl: "https://cloud.baidu.com/product/qianfan_modelbuilder",
    apiKeyUrl:
      "https://console.bce.baidu.com/qianfan/ais/console/applicationConsole/application",
    category: "cn_official",
    icon: "baidu",
    iconColor: "#2932E1",
    endpointCandidates: ["https://qianfan.baidubce.com/anthropic/coding"],
  },
  bailian: {
    name: "Bailian",
    websiteUrl: "https://bailian.console.aliyun.com",
    category: "cn_official",
    icon: "bailian",
    iconColor: "#624AFF",
  },
  "bailian-for-coding": {
    name: "Bailian For Coding",
    websiteUrl: "https://bailian.console.aliyun.com",
    category: "cn_official",
    icon: "bailian",
    iconColor: "#624AFF",
  },
  kimi: {
    name: "Kimi",
    websiteUrl: "https://platform.kimi.com?aff=cc-switch",
    category: "cn_official",
    primePartner: true,
    icon: "kimi",
    iconColor: "#6366F1",
  },
  "kimi-for-coding": {
    name: "Kimi For Coding",
    websiteUrl: "https://www.kimi.com/code/?aff=cc-switch",
    category: "cn_official",
    primePartner: true,
    icon: "kimi",
    iconColor: "#6366F1",
  },
  stepfun: {
    name: "StepFun",
    websiteUrl: "https://platform.stepfun.com/step-plan",
    apiKeyUrl: "https://platform.stepfun.com/interface-key",
    category: "cn_official",
    icon: "stepfun",
    iconColor: "#16D6D2",
  },
  "stepfun-en": {
    name: "StepFun en",
    websiteUrl: "https://platform.stepfun.ai/step-plan",
    apiKeyUrl: "https://platform.stepfun.ai/interface-key",
    category: "cn_official",
    icon: "stepfun",
    iconColor: "#16D6D2",
    endpointCandidates: ["https://api.stepfun.ai/step_plan"],
  },
  modelscope: {
    name: "ModelScope",
    websiteUrl: "https://modelscope.cn",
    category: "aggregator",
    icon: "modelscope",
    iconColor: "#624AFF",
  },
  "kat-coder": {
    name: "KAT-Coder",
    websiteUrl: "https://console.streamlake.ai",
    apiKeyUrl: "https://console.streamlake.ai/console/api-key",
    category: "cn_official",
    icon: "catcoder",
  },
  longcat: {
    name: "Longcat",
    websiteUrl: "https://longcat.chat/platform",
    apiKeyUrl: "https://longcat.chat/platform/api_keys",
    category: "cn_official",
    icon: "longcat",
    iconColor: "#29E154",
  },
  minimax: {
    name: "MiniMax",
    websiteUrl: "https://platform.minimaxi.com",
    apiKeyUrl: "https://platform.minimaxi.com/subscribe/coding-plan",
    category: "cn_official",
    partnerPromotionKey: "minimax_cn",
    icon: "minimax",
    iconColor: "#FF6B6B",
    theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" },
  },
  "minimax-en": {
    name: "MiniMax en",
    websiteUrl: "https://platform.minimax.io",
    apiKeyUrl: "https://platform.minimax.io/subscribe/coding-plan",
    category: "cn_official",
    partnerPromotionKey: "minimax_en",
    icon: "minimax",
    iconColor: "#FF6B6B",
    theme: { backgroundColor: "#f64551", textColor: "#FFFFFF" },
  },
  bailing: {
    name: "BaiLing",
    websiteUrl: "https://alipaytbox.yuque.com/sxs0ba/ling/get_started",
    category: "cn_official",
  },
  aihubmix: {
    name: "AiHubMix",
    websiteUrl: "https://aihubmix.com",
    apiKeyUrl: "https://aihubmix.com",
    category: "aggregator",
    icon: "aihubmix",
    iconColor: "#006FFB",
  },
  cherryin: {
    name: "CherryIN",
    websiteUrl: "https://open.cherryin.ai",
    apiKeyUrl: "https://open.cherryin.ai/console/token",
    category: "aggregator",
    icon: "cherryin",
    endpointCandidates: ["https://open.cherryin.net"],
  },
  siliconflow: {
    name: "SiliconFlow",
    websiteUrl: "https://siliconflow.cn",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    icon: "siliconflow",
    iconColor: "#6E29F6",
  },
  "siliconflow-en": {
    name: "SiliconFlow en",
    websiteUrl: "https://siliconflow.com",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    icon: "siliconflow",
    iconColor: "#000000",
  },
  dmxapi: {
    name: "DMXAPI",
    websiteUrl: "https://www.dmxapi.cn",
    apiKeyUrl: "https://www.dmxapi.cn",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "dmxapi",
  },
  packycode: {
    name: "PackyCode",
    websiteUrl: "https://www.packyapi.com",
    apiKeyUrl: "https://www.packyapi.com/register?aff=cc-switch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "packycode",
    icon: "packycode",
  },
  "apikey-fun": {
    name: "APIKEY.FUN",
    websiteUrl: "https://apikey.fun",
    apiKeyUrl: "https://apikey.fun/register?aff=CCSwitch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "apikeyfun",
    icon: "apikeyfun",
    endpointCandidates: ["https://api.apikey.fun", "https://slb.apikey.fun"],
  },
  apinebula: {
    name: "APINebula",
    websiteUrl: "https://apinebula.com",
    apiKeyUrl: "https://apinebula.com/02rw5X",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "apinebula",
    icon: "apinebula",
    endpointCandidates: ["https://apinebula.com"],
  },
  atlascloud: {
    name: "AtlasCloud",
    websiteUrl: "https://www.atlascloud.ai/console/coding-plan",
    apiKeyUrl: "https://www.atlascloud.ai/console/coding-plan",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "atlascloud",
    icon: "atlascloud",
  },
  sudocode: {
    name: "SudoCode",
    websiteUrl: "https://sudocode.chat",
    apiKeyUrl:
      "https://sudocode.chat/register?utm_source=ccswitch&utm_medium=partner",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "sudocode",
    icon: "sudocode",
  },
  claudeapi: {
    name: "ClaudeAPI",
    websiteUrl: "https://claudeapi.com",
    apiKeyUrl: "https://console.claudeapi.com/register?aff=pCLD",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "claudeapi",
    icon: "claudeapi",
  },
  code0: {
    name: "Code0",
    websiteUrl: "https://code0.ai",
    apiKeyUrl: "https://code0.ai/agent/register/B2XHxGjGmRvqgznY",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "code0",
    icon: "code0",
  },
  nekocode: {
    name: "NekoCode",
    websiteUrl: "https://nekocode.ai",
    apiKeyUrl: "https://nekocode.ai?aff=CCSWITCH",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "nekocode",
    icon: "nekocode",
  },
  claudecn: {
    name: "ClaudeCN",
    websiteUrl: "https://claudecn.top",
    apiKeyUrl: "https://claudecn.top/register?aff=ccswitch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "claudecn",
    icon: "claudecn",
  },
  runapi: {
    name: "RunAPI",
    websiteUrl: "https://runapi.co",
    apiKeyUrl: "https://runapi.co",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "runapi",
    icon: "runapi",
  },
  relaxycode: {
    name: "RelaxyCode",
    websiteUrl: "https://www.relaxycode.com",
    apiKeyUrl: "https://www.relaxycode.com/register",
    category: "third_party",
    icon: "relaxcode",
  },
  cubence: {
    name: "Cubence",
    websiteUrl: "https://cubence.com",
    apiKeyUrl: "https://cubence.com/signup?code=CCSWITCH&source=ccs",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "cubence",
    icon: "cubence",
    iconColor: "#000000",
  },
  aigocode: {
    name: "AIGoCode",
    websiteUrl: "https://aigocode.com",
    apiKeyUrl: "https://aigocode.com/invite/CC-SWITCH",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "aigocode",
    icon: "aigocode",
    iconColor: "#5B7FFF",
    endpointCandidates: ["https://api.aigocode.com"],
  },
  rightcode: {
    name: "RightCode",
    websiteUrl: "https://www.right.codes",
    apiKeyUrl: "https://www.right.codes/register?aff=CCSWITCH",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "rightcode",
    icon: "rc",
    iconColor: "#E96B2C",
  },
  aicodemirror: {
    name: "AICodeMirror",
    websiteUrl: "https://www.aicodemirror.com",
    apiKeyUrl: "https://www.aicodemirror.com/register?invitecode=9915W3",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "aicodemirror",
    icon: "aicodemirror",
    iconColor: "#000000",
  },
  crazyrouter: {
    name: "CrazyRouter",
    websiteUrl: "https://www.crazyrouter.com",
    apiKeyUrl: "https://www.crazyrouter.com/register?aff=OZcm&ref=cc-switch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "crazyrouter",
    icon: "crazyrouter",
    iconColor: "#000000",
    endpointCandidates: ["https://cn.crazyrouter.com"],
  },
  sssaicode: {
    name: "SSSAiCode",
    websiteUrl: "https://sssaicodeapi.com",
    apiKeyUrl: "https://sssaicodeapi.com/register?ref=DCP0SM",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "sssaicode",
    icon: "sssaicode",
    iconColor: "#000000",
    endpointCandidates: [
      "https://node-hk.sssaicodeapi.com/api",
      "https://node-hk.sssaiapi.com/api",
      "https://node-cf.sssaicodeapi.com/api",
    ],
  },
  compshare: {
    name: "Compshare",
    nameKey: "providerForm.presets.ucloud",
    websiteUrl: "https://www.compshare.cn",
    apiKeyUrl:
      "https://www.compshare.cn/coding-plan?ytag=GPU_YY_YX_git_cc-switch",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "ucloud",
    icon: "ucloud",
    iconColor: "#000000",
    endpointCandidates: ["https://api.modelverse.cn"],
  },
  "compshare-coding-plan": {
    name: "Compshare Coding Plan",
    nameKey: "providerForm.presets.ucloudCoding",
    websiteUrl: "https://www.compshare.cn",
    apiKeyUrl:
      "https://www.compshare.cn/coding-plan?ytag=GPU_YY_YX_git_cc-switch",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "ucloud",
    icon: "ucloud",
    iconColor: "#000000",
    endpointCandidates: ["https://cp.compshare.cn"],
  },
  micu: {
    name: "Micu",
    websiteUrl: "https://www.micuapi.ai",
    apiKeyUrl: "https://www.micuapi.ai/register?aff=aOYQ",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "micu",
    icon: "micu",
    iconColor: "#000000",
  },
  "etok-ai": {
    name: "ETok.ai",
    websiteUrl: "https://etok.ai",
    apiKeyUrl: "https://etok.ai",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "etok",
    icon: "etok",
    iconColor: "#000000",
  },
  "e-flowcode": {
    name: "E-FlowCode",
    websiteUrl: "https://e-flowcode.cc",
    apiKeyUrl: "https://e-flowcode.cc",
    category: "third_party",
    icon: "eflowcode",
    iconColor: "#000000",
    endpointCandidates: ["https://e-flowcode.cc"],
  },
  openrouter: {
    name: "OpenRouter",
    websiteUrl: "https://openrouter.ai",
    apiKeyUrl: "https://openrouter.ai/keys",
    category: "aggregator",
    icon: "openrouter",
    iconColor: "#6566F1",
  },
  therouter: {
    name: "TheRouter",
    websiteUrl: "https://therouter.ai",
    apiKeyUrl: "https://dashboard.therouter.ai",
    category: "aggregator",
    endpointCandidates: ["https://api.therouter.ai"],
  },
  "novita-ai": {
    name: "Novita AI",
    websiteUrl: "https://novita.ai",
    apiKeyUrl: "https://novita.ai",
    category: "aggregator",
    icon: "novita",
    iconColor: "#000000",
  },
  "github-copilot": {
    name: "GitHub Copilot",
    websiteUrl: "https://github.com/features/copilot",
    category: "third_party",
    icon: "github",
    iconColor: "#000000",
  },
  codex: {
    name: "Codex",
    websiteUrl: "https://openai.com/chatgpt/pricing",
    category: "third_party",
    icon: "openai",
    iconColor: "#000000",
  },
  nvidia: {
    name: "Nvidia",
    websiteUrl: "https://build.nvidia.com",
    apiKeyUrl: "https://build.nvidia.com/settings/api-keys",
    category: "aggregator",
    icon: "nvidia",
    iconColor: "#000000",
  },
  pipellm: {
    name: "PIPELLM",
    websiteUrl: "https://code.pipellm.ai",
    apiKeyUrl: "https://code.pipellm.ai/login?ref=uvw650za",
    category: "aggregator",
    icon: "pipellm",
  },
  "xiaomi-mimo": {
    name: "Xiaomi MiMo",
    websiteUrl: "https://platform.xiaomimimo.com",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/api-keys",
    category: "cn_official",
    icon: "xiaomimimo",
    iconColor: "#000000",
  },
  "xiaomi-mimo-token-plan-china": {
    name: "Xiaomi MiMo Token Plan (China)",
    websiteUrl: "https://platform.xiaomimimo.com/#/token-plan",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/plan-manage",
    category: "cn_official",
    icon: "xiaomimimo",
    iconColor: "#000000",
  },
  "aws-bedrock-aksk": {
    name: "AWS Bedrock (AKSK)",
    websiteUrl: "https://aws.amazon.com/bedrock/",
    category: "cloud_provider",
    icon: "aws",
    iconColor: "#FF9900",
  },
  "aws-bedrock-api-key": {
    name: "AWS Bedrock (API Key)",
    websiteUrl: "https://aws.amazon.com/bedrock/",
    category: "cloud_provider",
    icon: "aws",
    iconColor: "#FF9900",
  },
  "openai-official": {
    name: "OpenAI Official",
    websiteUrl: "https://chatgpt.com/codex",
    category: "official",
    isOfficial: true,
    icon: "openai",
    iconColor: "#00A67E",
    theme: { icon: "codex", backgroundColor: "#1F2937", textColor: "#FFFFFF" },
  },
  "azure-openai": {
    name: "Azure OpenAI",
    websiteUrl:
      "https://learn.microsoft.com/en-us/azure/ai-foundry/openai/how-to/codex",
    category: "third_party",
    isOfficial: true,
    icon: "azure",
    iconColor: "#0078D4",
    endpointCandidates: ["https://YOUR_RESOURCE_NAME.openai.azure.com/openai"],
    theme: { icon: "codex", backgroundColor: "#0078D4", textColor: "#FFFFFF" },
  },
  "google-official": {
    name: "Google Official",
    websiteUrl: "https://ai.google.dev/",
    apiKeyUrl: "https://aistudio.google.com/apikey",
    category: "official",
    partnerPromotionKey: "google-official",
    icon: "gemini",
    iconColor: "#4285F4",
    theme: { icon: "gemini", backgroundColor: "#4285F4", textColor: "#FFFFFF" },
  },
  custom: {
    name: "自定义",
    websiteUrl: "",
    category: "custom",
  },
  "stepfun-step-plan": {
    name: "StepFun Step Plan",
    websiteUrl: "https://platform.stepfun.com/docs/zh/step-plan/overview",
    apiKeyUrl: "https://platform.stepfun.com/interface-key",
    category: "cn_official",
    icon: "stepfun",
    iconColor: "#005AFF",
  },
  "aws-bedrock": {
    name: "AWS Bedrock",
    websiteUrl: "https://aws.amazon.com/bedrock/",
    category: "cloud_provider",
    icon: "aws",
    iconColor: "#FF9900",
  },
  "oh-my-opencode": {
    name: "Oh My OpenCode",
    websiteUrl: "https://github.com/code-yeongyu/oh-my-openagent",
    category: "omo",
    icon: "opencode",
    iconColor: "#8B5CF6",
  },
  "oh-my-opencode-slim": {
    name: "Oh My OpenCode Slim",
    websiteUrl: "https://github.com/alvinunreal/oh-my-opencode-slim",
    category: "omo-slim",
    icon: "opencode",
    iconColor: "#6366F1",
  },
  "qwen-coder": {
    name: "Qwen Coder",
    websiteUrl: "https://bailian.console.aliyun.com",
    apiKeyUrl: "https://bailian.console.aliyun.com/#/api-key",
    category: "cn_official",
    icon: "qwen",
    iconColor: "#FF6A00",
  },
  "together-ai": {
    name: "Together AI",
    nameKey: "providerForm.presets.together",
    websiteUrl: "https://together.ai",
    apiKeyUrl: "https://api.together.ai/settings/api-keys",
    category: "aggregator",
    icon: "together",
    iconColor: "#0F6FFF",
  },
  "nous-research": {
    name: "Nous Research",
    websiteUrl: "https://nousresearch.com",
    apiKeyUrl: "https://portal.nousresearch.com/",
    category: "official",
    isOfficial: true,
    icon: "hermes",
    iconColor: "#7C3AED",
  },
  "claude-desktop-official": {
    name: "Claude Desktop Official",
    websiteUrl: "https://claude.ai/download",
    category: "official",
    icon: "anthropic",
    iconColor: "#D4915D",
    theme: { icon: "claude", backgroundColor: "#D97757", textColor: "#FFFFFF" },
  },
} satisfies Record<string, PresetVendorInfo>;

export type PresetVendorId = keyof typeof PRESET_VENDORS;

export function isPresetVendorId(id: string): id is PresetVendorId {
  return Object.prototype.hasOwnProperty.call(PRESET_VENDORS, id);
}

export function getPresetVendor(id: PresetVendorId): PresetVendorInfo {
  return PRESET_VENDORS[id];
}

/** All vendors, in registry order. */
export function listPresetVendors(): PresetVendor[] {
  return Object.entries(PRESET_VENDORS).map(([id, vendor]) => ({
    id,
    ...vendor,
  }));
}
