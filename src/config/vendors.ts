import type { ProviderCategory } from "@/types";

/**
 * Vendor metadata shared by every app's preset catalog. A vendor's links,
 * category, partner flags and icon are declared here once; catalogs spread
 * `vendorFields(id)` into their preset and add only app-specific config.
 *
 * Vendors whose values still differ between catalogs (DeepSeek, Bailian, Kimi,
 * StepFun, ModelScope, BaiLing, DMXAPI, OpenRouter) and single-catalog presets
 * still declare these fields inline (CCS-199).
 */
export interface VendorMeta {
  websiteUrl: string;
  apiKeyUrl?: string;
  category: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  icon?: string;
  iconColor?: string;
}

const SHENGSUANYUN_REFERRAL_URL =
  "https://www.shengsuanyun.com/?from=CH_4HHXMRYF";
const KIMI_CODE_URL = "https://www.kimi.com/code/?aff=cc-switch";

export const VENDORS = {
  shengsuanyun: {
    websiteUrl: SHENGSUANYUN_REFERRAL_URL,
    apiKeyUrl: SHENGSUANYUN_REFERRAL_URL,
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "shengsuanyun",
    icon: "shengsuanyun",
  },
  "kimi-for-coding": {
    websiteUrl: KIMI_CODE_URL,
    apiKeyUrl: KIMI_CODE_URL,
    category: "cn_official",
    icon: "kimi",
    iconColor: "#6366F1",
  },
  // PatewayAI
  patewayai: {
    websiteUrl: "https://pateway.ai",
    apiKeyUrl: "https://pateway.ai/?ch=etzpm8&aff=WB6M6F67#/",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "patewayai",
    icon: "pateway",
  },
  // 火山Agentplan
  "volcengine-agentplan": {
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
  // BytePlus
  byteplus: {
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
  // DouBaoSeed
  doubaoseed: {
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
  // CCSub
  ccsub: {
    websiteUrl: "https://www.ccsub.net",
    apiKeyUrl: "https://www.ccsub.net/register?ref=Y6Z8DXEA",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "ccsub",
    icon: "ccsub",
  },
  // SubRouter
  subrouter: {
    websiteUrl: "https://subrouter.ai",
    apiKeyUrl: "https://subrouter.ai/register?aff=l3ri",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "subrouter",
    icon: "subrouter",
  },
  // Unity2.ai
  "unity2-ai": {
    websiteUrl: "https://unity2.ai",
    apiKeyUrl: "https://unity2.ai/register?source=ccs",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "unity2",
    icon: "unity2",
  },
  // Qiniu
  qiniu: {
    websiteUrl: "https://s.qiniu.com/nMvAvy",
    apiKeyUrl: "https://s.qiniu.com/nMvAvy",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "qiniu",
    icon: "qiniu",
  },
  // FennoAI
  fennoai: {
    websiteUrl: "https://api.fenno.ai",
    apiKeyUrl:
      "https://api.fenno.ai/register?redirect=/purchase?tab=subscription%26group=16&aff=P9MR3D3PLCNL",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "fenno",
    icon: "fenno",
  },
  // ZetaAPI
  zetaapi: {
    websiteUrl: "https://zetaapi.ai",
    apiKeyUrl: "https://zetaapi.ai/go/ccs",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "zetaapi",
    icon: "zetaapi",
  },
  // TeamoRouter
  teamorouter: {
    websiteUrl: "https://teamorouter.com",
    apiKeyUrl:
      "https://teamorouter.com/?utm_source=cc_switch&utm_medium=referral&utm_campaign=ai_directory",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "teamorouter",
    icon: "teamorouter",
  },
  // Amux
  amux: {
    websiteUrl: "https://amux.ai",
    apiKeyUrl: "https://amux.ai",
    category: "aggregator",
    icon: "amux",
  },
  // Gemini Native
  "gemini-native": {
    websiteUrl: "https://ai.google.dev/gemini-api",
    apiKeyUrl: "https://aistudio.google.com/app/apikey",
    category: "third_party",
    icon: "gemini",
    iconColor: "#4285F4",
  },
  // OpenCode Go
  "opencode-go": {
    websiteUrl: "https://opencode.ai/go",
    apiKeyUrl: "https://opencode.ai/go?ref=2YTRG2NGTX",
    category: "third_party",
    partnerPromotionKey: "opencode_go",
    icon: "opencode",
    iconColor: "#211E1E",
  },
  // Zhipu GLM
  "zhipu-glm": {
    websiteUrl: "https://open.bigmodel.cn",
    apiKeyUrl: "https://www.bigmodel.cn/claude-code?ic=RRVJPB5SII",
    category: "cn_official",
    icon: "zhipu",
    iconColor: "#0F62FE",
  },
  // Zhipu GLM en
  "zhipu-glm-en": {
    websiteUrl: "https://z.ai",
    apiKeyUrl: "https://z.ai/subscribe?ic=8JVLJQFSKB",
    category: "cn_official",
    icon: "zhipu",
    iconColor: "#0F62FE",
  },
  // Baidu Qianfan Coding Plan
  "baidu-qianfan-coding-plan": {
    websiteUrl: "https://cloud.baidu.com/product/qianfan_modelbuilder",
    apiKeyUrl:
      "https://console.bce.baidu.com/qianfan/ais/console/applicationConsole/application",
    category: "cn_official",
    icon: "baidu",
    iconColor: "#2932E1",
  },
  // Bailian For Coding
  "bailian-for-coding": {
    websiteUrl: "https://bailian.console.aliyun.com",
    category: "cn_official",
    icon: "bailian",
    iconColor: "#7B68FF",
  },
  // StepFun en
  "stepfun-en": {
    websiteUrl: "https://platform.stepfun.ai/step-plan",
    apiKeyUrl: "https://platform.stepfun.ai/interface-key",
    category: "cn_official",
    icon: "stepfun",
    iconColor: "#16D6D2",
  },
  // KAT-Coder
  "kat-coder": {
    websiteUrl: "https://console.streamlake.ai",
    apiKeyUrl: "https://console.streamlake.ai/console/api-key",
    category: "cn_official",
    icon: "catcoder",
  },
  // Longcat
  longcat: {
    websiteUrl: "https://longcat.chat/platform",
    apiKeyUrl: "https://longcat.chat/platform/api_keys",
    category: "cn_official",
    icon: "longcat",
    iconColor: "#29E154",
  },
  // MiniMax
  minimax: {
    websiteUrl: "https://platform.minimaxi.com",
    apiKeyUrl: "https://platform.minimaxi.com/subscribe/coding-plan",
    category: "cn_official",
    partnerPromotionKey: "minimax_cn",
    icon: "minimax",
    iconColor: "#FF6B6B",
  },
  // MiniMax en
  "minimax-en": {
    websiteUrl: "https://platform.minimax.io",
    apiKeyUrl: "https://platform.minimax.io/subscribe/coding-plan",
    category: "cn_official",
    partnerPromotionKey: "minimax_en",
    icon: "minimax",
    iconColor: "#FF6B6B",
  },
  // AiHubMix
  aihubmix: {
    websiteUrl: "https://aihubmix.com",
    apiKeyUrl: "https://aihubmix.com",
    category: "aggregator",
    icon: "aihubmix",
    iconColor: "#006FFB",
  },
  // CherryIN
  cherryin: {
    websiteUrl: "https://open.cherryin.ai",
    apiKeyUrl: "https://open.cherryin.ai/console/token",
    category: "aggregator",
    icon: "cherryin",
  },
  // SiliconFlow
  siliconflow: {
    websiteUrl: "https://siliconflow.cn",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    icon: "siliconflow",
    iconColor: "#6E29F6",
  },
  // SiliconFlow en
  "siliconflow-en": {
    websiteUrl: "https://siliconflow.com",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    icon: "siliconflow",
    iconColor: "#000000",
  },
  // PackyCode
  packycode: {
    websiteUrl: "https://www.packyapi.com",
    apiKeyUrl: "https://www.packyapi.com/register?aff=cc-switch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "packycode",
    icon: "packycode",
  },
  // APIKEY.FUN
  "apikey-fun": {
    websiteUrl: "https://apikey.fun",
    apiKeyUrl: "https://apikey.fun/register?aff=CCSwitch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "apikeyfun",
    icon: "apikeyfun",
  },
  // APINebula
  apinebula: {
    websiteUrl: "https://apinebula.com",
    apiKeyUrl: "https://apinebula.com/02rw5X",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "apinebula",
    icon: "apinebula",
  },
  // AtlasCloud
  atlascloud: {
    websiteUrl: "https://www.atlascloud.ai/console/coding-plan",
    apiKeyUrl: "https://www.atlascloud.ai/console/coding-plan",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "atlascloud",
    icon: "atlascloud",
  },
  // SudoCode
  sudocode: {
    websiteUrl: "https://sudocode.chat",
    apiKeyUrl:
      "https://sudocode.chat/register?utm_source=ccswitch&utm_medium=partner",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "sudocode",
    icon: "sudocode",
  },
  // ClaudeAPI
  claudeapi: {
    websiteUrl: "https://claudeapi.com",
    apiKeyUrl: "https://console.claudeapi.com/register?aff=pCLD",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "claudeapi",
    icon: "claudeapi",
  },
  // Code0
  code0: {
    websiteUrl: "https://code0.ai",
    apiKeyUrl: "https://code0.ai/agent/register/B2XHxGjGmRvqgznY",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "code0",
    icon: "code0",
  },
  // NekoCode
  nekocode: {
    websiteUrl: "https://nekocode.ai",
    apiKeyUrl: "https://nekocode.ai?aff=CCSWITCH",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "nekocode",
    icon: "nekocode",
  },
  // ClaudeCN
  claudecn: {
    websiteUrl: "https://claudecn.top",
    apiKeyUrl: "https://claudecn.top/register?aff=ccswitch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "claudecn",
    icon: "claudecn",
  },
  // RunAPI
  runapi: {
    websiteUrl: "https://runapi.co",
    apiKeyUrl: "https://runapi.co",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "runapi",
    icon: "runapi",
  },
  // RelaxyCode
  relaxycode: {
    websiteUrl: "https://www.relaxycode.com",
    apiKeyUrl: "https://www.relaxycode.com/register",
    category: "third_party",
    icon: "relaxcode",
  },
  // Cubence
  cubence: {
    websiteUrl: "https://cubence.com",
    apiKeyUrl: "https://cubence.com/signup?code=CCSWITCH&source=ccs",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "cubence",
    icon: "cubence",
    iconColor: "#000000",
  },
  // AIGoCode
  aigocode: {
    websiteUrl: "https://aigocode.com",
    apiKeyUrl: "https://aigocode.com/invite/CC-SWITCH",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "aigocode",
    icon: "aigocode",
    iconColor: "#5B7FFF",
  },
  // RightCode
  rightcode: {
    websiteUrl: "https://www.right.codes",
    apiKeyUrl: "https://www.right.codes/register?aff=CCSWITCH",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "rightcode",
    icon: "rc",
    iconColor: "#E96B2C",
  },
  // AICodeMirror
  aicodemirror: {
    websiteUrl: "https://www.aicodemirror.com",
    apiKeyUrl: "https://www.aicodemirror.com/register?invitecode=9915W3",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "aicodemirror",
    icon: "aicodemirror",
    iconColor: "#000000",
  },
  // CrazyRouter
  crazyrouter: {
    websiteUrl: "https://www.crazyrouter.com",
    apiKeyUrl: "https://www.crazyrouter.com/register?aff=OZcm&ref=cc-switch",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "crazyrouter",
    icon: "crazyrouter",
  },
  // SSSAiCode
  sssaicode: {
    websiteUrl: "https://sssaicodeapi.com",
    apiKeyUrl: "https://sssaicodeapi.com/register?ref=DCP0SM",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "sssaicode",
    icon: "sssaicode",
    iconColor: "#000000",
  },
  // Compshare
  compshare: {
    websiteUrl: "https://www.compshare.cn",
    apiKeyUrl:
      "https://www.compshare.cn/coding-plan?ytag=GPU_YY_YX_git_cc-switch",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "ucloud",
    icon: "ucloud",
    iconColor: "#000000",
  },
  // Compshare Coding Plan
  "compshare-coding-plan": {
    websiteUrl: "https://www.compshare.cn",
    apiKeyUrl:
      "https://www.compshare.cn/coding-plan?ytag=GPU_YY_YX_git_cc-switch",
    category: "aggregator",
    isPartner: true,
    partnerPromotionKey: "ucloud",
    icon: "ucloud",
    iconColor: "#000000",
  },
  // Micu
  micu: {
    websiteUrl: "https://www.micuapi.ai",
    apiKeyUrl: "https://www.micuapi.ai/register?aff=aOYQ",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "micu",
    icon: "micu",
    iconColor: "#000000",
  },
  // ETok.ai
  "etok-ai": {
    websiteUrl: "https://etok.ai",
    apiKeyUrl: "https://etok.ai",
    category: "third_party",
    isPartner: true,
    partnerPromotionKey: "etok",
    icon: "etok",
    iconColor: "#000000",
  },
  // E-FlowCode
  "e-flowcode": {
    websiteUrl: "https://e-flowcode.cc",
    apiKeyUrl: "https://e-flowcode.cc",
    category: "third_party",
    icon: "eflowcode",
    iconColor: "#000000",
  },
  // TheRouter
  therouter: {
    websiteUrl: "https://therouter.ai",
    apiKeyUrl: "https://dashboard.therouter.ai",
    category: "aggregator",
  },
  // Novita AI
  "novita-ai": {
    websiteUrl: "https://novita.ai",
    apiKeyUrl: "https://novita.ai",
    category: "aggregator",
    icon: "novita",
    iconColor: "#000000",
  },
  // GitHub Copilot
  "github-copilot": {
    websiteUrl: "https://github.com/features/copilot",
    category: "third_party",
    icon: "github",
  },
  // Codex
  codex: {
    websiteUrl: "https://openai.com/chatgpt/pricing",
    category: "third_party",
    icon: "openai",
  },
  // Nvidia
  nvidia: {
    websiteUrl: "https://build.nvidia.com",
    apiKeyUrl: "https://build.nvidia.com/settings/api-keys",
    category: "aggregator",
    icon: "nvidia",
    iconColor: "#000000",
  },
  // PIPELLM
  pipellm: {
    websiteUrl: "https://code.pipellm.ai",
    apiKeyUrl: "https://code.pipellm.ai/login?ref=uvw650za",
    category: "aggregator",
    icon: "pipellm",
  },
  // Xiaomi MiMo
  "xiaomi-mimo": {
    websiteUrl: "https://platform.xiaomimimo.com",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/api-keys",
    category: "cn_official",
    icon: "xiaomimimo",
  },
  // Xiaomi MiMo Token Plan (China)
  "xiaomi-mimo-token-plan-china": {
    websiteUrl: "https://platform.xiaomimimo.com/#/token-plan",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/plan-manage",
    category: "cn_official",
    icon: "xiaomimimo",
  },
  // AWS Bedrock
  "aws-bedrock": {
    websiteUrl: "https://aws.amazon.com/bedrock/",
    category: "cloud_provider",
    icon: "aws",
    iconColor: "#FF9900",
  },
} as const satisfies Record<string, VendorMeta>;

export type VendorId = keyof typeof VENDORS;

/** The vendor's shared preset fields, to spread into an app preset. */
export const vendorFields = <Id extends VendorId>(
  id: Id,
): (typeof VENDORS)[Id] => VENDORS[id];
