/**
 * Vendor registry (REF-18): metadata shared by every app's preset for the same
 * vendor. Pure JSON-serialisable data so it can later ship in a remote feed (FEAT-05).
 *
 * Only vendors whose metadata was identical across all preset files were moved here;
 * vendors with per-app differences keep their fields inline until the drift is resolved.
 */
import type { ProviderCategory } from "../../types";

export interface VendorMeta {
  websiteUrl?: string;
  apiKeyUrl?: string;
  icon?: string;
  iconColor?: string;
  isPartner?: boolean;
  primePartner?: boolean;
  partnerPromotionKey?: string;
  category?: ProviderCategory;
  nameKey?: string;
}

export const VENDORS = {
  AIGoCode: {
    websiteUrl: "https://aigocode.com",
    apiKeyUrl: "https://aigocode.com/invite/CC-SWITCH",
    icon: "aigocode",
    iconColor: "#5B7FFF",
    isPartner: true,
    partnerPromotionKey: "aigocode",
    category: "third_party",
  },
  "APIKEY.FUN": {
    websiteUrl: "https://apikey.fun",
    apiKeyUrl: "https://apikey.fun/register?aff=CCSwitch",
    icon: "apikeyfun",
    isPartner: true,
    partnerPromotionKey: "apikeyfun",
    category: "third_party",
  },
  APINebula: {
    websiteUrl: "https://apinebula.com",
    apiKeyUrl: "https://apinebula.com/02rw5X",
    icon: "apinebula",
    isPartner: true,
    partnerPromotionKey: "apinebula",
    category: "third_party",
  },
  "AWS Bedrock": {
    websiteUrl: "https://aws.amazon.com/bedrock/",
    icon: "aws",
    iconColor: "#FF9900",
    category: "cloud_provider",
  },
  Amux: {
    websiteUrl: "https://amux.ai",
    apiKeyUrl: "https://amux.ai",
    icon: "amux",
    category: "aggregator",
  },
  AtlasCloud: {
    websiteUrl: "https://www.atlascloud.ai/console/coding-plan",
    apiKeyUrl: "https://www.atlascloud.ai/console/coding-plan",
    icon: "atlascloud",
    isPartner: true,
    partnerPromotionKey: "atlascloud",
    category: "aggregator",
  },
  "Baidu Qianfan Coding Plan": {
    websiteUrl: "https://cloud.baidu.com/product/qianfan_modelbuilder",
    apiKeyUrl:
      "https://console.bce.baidu.com/qianfan/ais/console/applicationConsole/application",
    icon: "baidu",
    iconColor: "#2932E1",
    category: "cn_official",
  },
  "Bailian For Coding": {
    websiteUrl: "https://bailian.console.aliyun.com",
    icon: "bailian",
    iconColor: "#624AFF",
    category: "cn_official",
  },
  BytePlus: {
    websiteUrl:
      "https://www.byteplus.com/en/product/modelark?utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://www.byteplus.com/en/product/modelark?utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    icon: "byteplus",
    iconColor: "#3370FF",
    isPartner: true,
    partnerPromotionKey: "byteplus",
    category: "cn_official",
  },
  CCSub: {
    websiteUrl: "https://www.ccsub.net",
    apiKeyUrl: "https://www.ccsub.net/register?ref=Y6Z8DXEA",
    icon: "ccsub",
    isPartner: true,
    partnerPromotionKey: "ccsub",
    category: "aggregator",
  },
  CherryIN: {
    websiteUrl: "https://open.cherryin.ai",
    apiKeyUrl: "https://open.cherryin.ai/console/token",
    icon: "cherryin",
    category: "aggregator",
  },
  ClaudeAPI: {
    websiteUrl: "https://claudeapi.com",
    apiKeyUrl: "https://console.claudeapi.com/register?aff=pCLD",
    icon: "claudeapi",
    isPartner: true,
    partnerPromotionKey: "claudeapi",
    category: "aggregator",
  },
  ClaudeCN: {
    websiteUrl: "https://claudecn.top",
    apiKeyUrl: "https://claudecn.top/register?aff=ccswitch",
    icon: "claudecn",
    isPartner: true,
    partnerPromotionKey: "claudecn",
    category: "third_party",
  },
  Code0: {
    websiteUrl: "https://code0.ai",
    apiKeyUrl: "https://code0.ai/agent/register/B2XHxGjGmRvqgznY",
    icon: "code0",
    isPartner: true,
    partnerPromotionKey: "code0",
    category: "aggregator",
  },
  Codex: {
    websiteUrl: "https://openai.com/chatgpt/pricing",
    icon: "openai",
    iconColor: "#000000",
    category: "third_party",
  },
  Compshare: {
    websiteUrl: "https://www.compshare.cn",
    apiKeyUrl:
      "https://www.compshare.cn/coding-plan?ytag=GPU_YY_YX_git_cc-switch",
    icon: "ucloud",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "ucloud",
    category: "aggregator",
    nameKey: "providerForm.presets.ucloud",
  },
  "Compshare Coding Plan": {
    websiteUrl: "https://www.compshare.cn",
    apiKeyUrl:
      "https://www.compshare.cn/coding-plan?ytag=GPU_YY_YX_git_cc-switch",
    icon: "ucloud",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "ucloud",
    category: "aggregator",
    nameKey: "providerForm.presets.ucloudCoding",
  },
  Cubence: {
    websiteUrl: "https://cubence.com",
    apiKeyUrl: "https://cubence.com/signup?code=CCSWITCH&source=ccs",
    icon: "cubence",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "cubence",
    category: "third_party",
  },
  DouBaoSeed: {
    websiteUrl:
      "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey?apikey=%7B%7D&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey?apikey=%7B%7D&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    icon: "doubao",
    iconColor: "#3370FF",
    isPartner: true,
    partnerPromotionKey: "doubaoseed",
    category: "cn_official",
  },
  "E-FlowCode": {
    websiteUrl: "https://e-flowcode.cc",
    apiKeyUrl: "https://e-flowcode.cc",
    icon: "eflowcode",
    iconColor: "#000000",
    category: "third_party",
  },
  "ETok.ai": {
    websiteUrl: "https://etok.ai",
    apiKeyUrl: "https://etok.ai",
    icon: "etok",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "etok",
    category: "third_party",
  },
  FennoAI: {
    websiteUrl: "https://api.fenno.ai",
    apiKeyUrl:
      "https://api.fenno.ai/register?redirect=/purchase?tab=subscription%26group=16&aff=P9MR3D3PLCNL",
    icon: "fenno",
    isPartner: true,
    partnerPromotionKey: "fenno",
    category: "aggregator",
  },
  "Gemini Native": {
    websiteUrl: "https://ai.google.dev/gemini-api",
    apiKeyUrl: "https://aistudio.google.com/app/apikey",
    icon: "gemini",
    iconColor: "#4285F4",
    category: "third_party",
  },
  "GitHub Copilot": {
    websiteUrl: "https://github.com/features/copilot",
    icon: "github",
    iconColor: "#000000",
    category: "third_party",
  },
  "KAT-Coder": {
    websiteUrl: "https://console.streamlake.ai",
    apiKeyUrl: "https://console.streamlake.ai/console/api-key",
    icon: "catcoder",
    category: "cn_official",
  },
  Longcat: {
    websiteUrl: "https://longcat.chat/platform",
    apiKeyUrl: "https://longcat.chat/platform/api_keys",
    icon: "longcat",
    iconColor: "#29E154",
    category: "cn_official",
  },
  Micu: {
    websiteUrl: "https://www.micuapi.ai",
    apiKeyUrl: "https://www.micuapi.ai/register?aff=aOYQ",
    icon: "micu",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "micu",
    category: "third_party",
  },
  MiniMax: {
    websiteUrl: "https://platform.minimaxi.com",
    apiKeyUrl: "https://platform.minimaxi.com/subscribe/coding-plan",
    icon: "minimax",
    iconColor: "#FF6B6B",
    partnerPromotionKey: "minimax_cn",
    category: "cn_official",
  },
  "MiniMax en": {
    websiteUrl: "https://platform.minimax.io",
    apiKeyUrl: "https://platform.minimax.io/subscribe/coding-plan",
    icon: "minimax",
    iconColor: "#FF6B6B",
    partnerPromotionKey: "minimax_en",
    category: "cn_official",
  },
  NekoCode: {
    websiteUrl: "https://nekocode.ai",
    apiKeyUrl: "https://nekocode.ai?aff=CCSWITCH",
    icon: "nekocode",
    isPartner: true,
    partnerPromotionKey: "nekocode",
    category: "aggregator",
  },
  "Novita AI": {
    websiteUrl: "https://novita.ai",
    apiKeyUrl: "https://novita.ai",
    icon: "novita",
    iconColor: "#000000",
    category: "aggregator",
  },
  Nvidia: {
    websiteUrl: "https://build.nvidia.com",
    apiKeyUrl: "https://build.nvidia.com/settings/api-keys",
    icon: "nvidia",
    iconColor: "#000000",
    category: "aggregator",
  },
  "OpenCode Go": {
    websiteUrl: "https://opencode.ai/go",
    apiKeyUrl: "https://opencode.ai/go?ref=2YTRG2NGTX",
    icon: "opencode",
    iconColor: "#211E1E",
    partnerPromotionKey: "opencode_go",
    category: "third_party",
  },
  PIPELLM: {
    websiteUrl: "https://code.pipellm.ai",
    apiKeyUrl: "https://code.pipellm.ai/login?ref=uvw650za",
    icon: "pipellm",
    category: "aggregator",
  },
  PackyCode: {
    websiteUrl: "https://www.packyapi.com",
    apiKeyUrl: "https://www.packyapi.com/register?aff=cc-switch",
    icon: "packycode",
    isPartner: true,
    partnerPromotionKey: "packycode",
    category: "third_party",
  },
  PatewayAI: {
    websiteUrl: "https://pateway.ai",
    apiKeyUrl: "https://pateway.ai/?ch=etzpm8&aff=WB6M6F67#/",
    icon: "pateway",
    isPartner: true,
    partnerPromotionKey: "patewayai",
    category: "third_party",
  },
  Qiniu: {
    websiteUrl: "https://s.qiniu.com/nMvAvy",
    apiKeyUrl: "https://s.qiniu.com/nMvAvy",
    icon: "qiniu",
    isPartner: true,
    partnerPromotionKey: "qiniu",
    category: "aggregator",
    nameKey: "providerForm.presets.qiniu",
  },
  RelaxyCode: {
    websiteUrl: "https://www.relaxycode.com",
    apiKeyUrl: "https://www.relaxycode.com/register",
    icon: "relaxcode",
    category: "third_party",
  },
  RightCode: {
    websiteUrl: "https://www.right.codes",
    apiKeyUrl: "https://www.right.codes/register?aff=CCSWITCH",
    icon: "rc",
    iconColor: "#E96B2C",
    isPartner: true,
    partnerPromotionKey: "rightcode",
    category: "third_party",
  },
  RunAPI: {
    websiteUrl: "https://runapi.co",
    apiKeyUrl: "https://runapi.co",
    icon: "runapi",
    isPartner: true,
    partnerPromotionKey: "runapi",
    category: "aggregator",
  },
  SSSAiCode: {
    websiteUrl: "https://sssaicodeapi.com",
    apiKeyUrl: "https://sssaicodeapi.com/register?ref=DCP0SM",
    icon: "sssaicode",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "sssaicode",
    category: "third_party",
  },
  Shengsuanyun: {
    websiteUrl: "https://www.shengsuanyun.com/?from=CH_4HHXMRYF",
    apiKeyUrl: "https://www.shengsuanyun.com/?from=CH_4HHXMRYF",
    icon: "shengsuanyun",
    isPartner: true,
    partnerPromotionKey: "shengsuanyun",
    category: "aggregator",
    nameKey: "providerForm.presets.shengsuanyun",
  },
  SiliconFlow: {
    websiteUrl: "https://siliconflow.cn",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    icon: "siliconflow",
    iconColor: "#6E29F6",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    category: "aggregator",
  },
  "SiliconFlow en": {
    websiteUrl: "https://siliconflow.com",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    icon: "siliconflow",
    iconColor: "#000000",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    category: "aggregator",
  },
  "StepFun en": {
    websiteUrl: "https://platform.stepfun.ai/step-plan",
    apiKeyUrl: "https://platform.stepfun.ai/interface-key",
    icon: "stepfun",
    iconColor: "#16D6D2",
    category: "cn_official",
  },
  SubRouter: {
    websiteUrl: "https://subrouter.ai",
    apiKeyUrl: "https://subrouter.ai/register?aff=l3ri",
    icon: "subrouter",
    isPartner: true,
    partnerPromotionKey: "subrouter",
    category: "aggregator",
  },
  SudoCode: {
    websiteUrl: "https://sudocode.chat",
    apiKeyUrl:
      "https://sudocode.chat/register?utm_source=ccswitch&utm_medium=partner",
    icon: "sudocode",
    isPartner: true,
    partnerPromotionKey: "sudocode",
    category: "third_party",
  },
  TeamoRouter: {
    websiteUrl: "https://teamorouter.com",
    apiKeyUrl:
      "https://teamorouter.com/?utm_source=cc_switch&utm_medium=referral&utm_campaign=ai_directory",
    icon: "teamorouter",
    isPartner: true,
    partnerPromotionKey: "teamorouter",
    category: "aggregator",
  },
  TheRouter: {
    websiteUrl: "https://therouter.ai",
    apiKeyUrl: "https://dashboard.therouter.ai",
    category: "aggregator",
  },
  "Unity2.ai": {
    websiteUrl: "https://unity2.ai",
    apiKeyUrl: "https://unity2.ai/register?source=ccs",
    icon: "unity2",
    isPartner: true,
    partnerPromotionKey: "unity2",
    category: "aggregator",
  },
  "Xiaomi MiMo": {
    websiteUrl: "https://platform.xiaomimimo.com",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/api-keys",
    icon: "xiaomimimo",
    iconColor: "#000000",
    category: "cn_official",
  },
  "Xiaomi MiMo Token Plan (China)": {
    websiteUrl: "https://platform.xiaomimimo.com/#/token-plan",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/plan-manage",
    icon: "xiaomimimo",
    iconColor: "#000000",
    category: "cn_official",
  },
  ZetaAPI: {
    websiteUrl: "https://zetaapi.ai",
    apiKeyUrl: "https://zetaapi.ai/go/ccs",
    icon: "zetaapi",
    isPartner: true,
    partnerPromotionKey: "zetaapi",
    category: "aggregator",
  },
  "Zhipu GLM": {
    websiteUrl: "https://open.bigmodel.cn",
    apiKeyUrl: "https://www.bigmodel.cn/claude-code?ic=RRVJPB5SII",
    icon: "zhipu",
    iconColor: "#0F62FE",
    category: "cn_official",
  },
  "Zhipu GLM en": {
    websiteUrl: "https://z.ai",
    apiKeyUrl: "https://z.ai/subscribe?ic=8JVLJQFSKB",
    icon: "zhipu",
    iconColor: "#0F62FE",
    category: "cn_official",
  },
  "\u706b\u5c71Agentplan": {
    websiteUrl:
      "https://www.volcengine.com/activity/codingplan?ac=MMAP8JTTCAQ2&rc=6J6FV5N2&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://www.volcengine.com/activity/codingplan?ac=MMAP8JTTCAQ2&rc=6J6FV5N2&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    icon: "huoshan",
    iconColor: "#3370FF",
    isPartner: true,
    partnerPromotionKey: "volcengine_agentplan",
    category: "cn_official",
  },
} as const satisfies Record<string, VendorMeta>;

export type VendorName = keyof typeof VENDORS;

/** Shared metadata for a vendor, spread into each app's preset entry. */
export const vendorMeta = <N extends VendorName>(
  name: N,
): (typeof VENDORS)[N] => VENDORS[name];
