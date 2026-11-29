/**
 * Shared vendor metadata for provider presets (REF-13).
 *
 * Each entry holds the fields that are identical across every app's preset
 * for that vendor (website / API-key links, partner flags, icon). Per-app
 * preset files spread these in, so a sponsor or URL change is made once.
 * `tests/config/presetSnapshots.test.ts` guards that the resulting preset
 * data is unchanged.
 */

export interface VendorMeta {
  websiteUrl?: string;
  apiKeyUrl?: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  icon?: string;
  iconColor?: string;
}

export const VENDOR_META = {
  // Shengsuanyun
  shengsuanyun: {
    websiteUrl: "https://www.shengsuanyun.com/?from=CH_4HHXMRYF",
    apiKeyUrl: "https://www.shengsuanyun.com/?from=CH_4HHXMRYF",
    isPartner: true,
    partnerPromotionKey: "shengsuanyun",
    icon: "shengsuanyun",
  },
  // PatewayAI
  patewayai: {
    websiteUrl: "https://pateway.ai",
    apiKeyUrl: "https://pateway.ai/?ch=etzpm8&aff=WB6M6F67#/",
    isPartner: true,
    partnerPromotionKey: "patewayai",
    icon: "pateway",
  },
  // 火山Agentplan
  agentplan: {
    websiteUrl:
      "https://www.volcengine.com/activity/codingplan?ac=MMAP8JTTCAQ2&rc=6J6FV5N2&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
    apiKeyUrl:
      "https://www.volcengine.com/activity/codingplan?ac=MMAP8JTTCAQ2&rc=6J6FV5N2&utm_campaign=hw&utm_content=ccswitch&utm_medium=devrel_tool_web&utm_source=OWO&utm_term=ccswitch",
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
    isPartner: true,
    partnerPromotionKey: "doubaoseed",
    icon: "doubao",
    iconColor: "#3370FF",
  },
  // CCSub
  ccsub: {
    websiteUrl: "https://www.ccsub.net",
    apiKeyUrl: "https://www.ccsub.net/register?ref=Y6Z8DXEA",
    isPartner: true,
    partnerPromotionKey: "ccsub",
    icon: "ccsub",
  },
  // SubRouter
  subrouter: {
    websiteUrl: "https://subrouter.ai",
    apiKeyUrl: "https://subrouter.ai/register?aff=l3ri",
    isPartner: true,
    partnerPromotionKey: "subrouter",
    icon: "subrouter",
  },
  // Unity2.ai
  "unity2-ai": {
    websiteUrl: "https://unity2.ai",
    apiKeyUrl: "https://unity2.ai/register?source=ccs",
    isPartner: true,
    partnerPromotionKey: "unity2",
    icon: "unity2",
  },
  // Qiniu
  qiniu: {
    websiteUrl: "https://s.qiniu.com/nMvAvy",
    apiKeyUrl: "https://s.qiniu.com/nMvAvy",
    isPartner: true,
    partnerPromotionKey: "qiniu",
    icon: "qiniu",
  },
  // FennoAI
  fennoai: {
    websiteUrl: "https://api.fenno.ai",
    apiKeyUrl:
      "https://api.fenno.ai/register?redirect=/purchase?tab=subscription%26group=16&aff=P9MR3D3PLCNL",
    isPartner: true,
    partnerPromotionKey: "fenno",
    icon: "fenno",
  },
  // ZetaAPI
  zetaapi: {
    websiteUrl: "https://zetaapi.ai",
    apiKeyUrl: "https://zetaapi.ai/go/ccs",
    isPartner: true,
    partnerPromotionKey: "zetaapi",
    icon: "zetaapi",
  },
  // TeamoRouter
  teamorouter: {
    websiteUrl: "https://teamorouter.com",
    apiKeyUrl:
      "https://teamorouter.com/?utm_source=cc_switch&utm_medium=referral&utm_campaign=ai_directory",
    isPartner: true,
    partnerPromotionKey: "teamorouter",
    icon: "teamorouter",
  },
  // Amux
  amux: {
    websiteUrl: "https://amux.ai",
    apiKeyUrl: "https://amux.ai",
    icon: "amux",
  },
  // Gemini Native
  "gemini-native": {
    websiteUrl: "https://ai.google.dev/gemini-api",
    apiKeyUrl: "https://aistudio.google.com/app/apikey",
    icon: "gemini",
    iconColor: "#4285F4",
  },
  // DeepSeek
  deepseek: {
    websiteUrl: "https://platform.deepseek.com",
    icon: "deepseek",
  },
  // OpenCode Go
  "opencode-go": {
    websiteUrl: "https://opencode.ai/go",
    apiKeyUrl: "https://opencode.ai/go?ref=2YTRG2NGTX",
    partnerPromotionKey: "opencode_go",
    icon: "opencode",
    iconColor: "#211E1E",
  },
  // Zhipu GLM
  "zhipu-glm": {
    websiteUrl: "https://open.bigmodel.cn",
    apiKeyUrl: "https://www.bigmodel.cn/claude-code?ic=RRVJPB5SII",
    icon: "zhipu",
    iconColor: "#0F62FE",
  },
  // Zhipu GLM en
  "zhipu-glm-en": {
    websiteUrl: "https://z.ai",
    apiKeyUrl: "https://z.ai/subscribe?ic=8JVLJQFSKB",
    icon: "zhipu",
    iconColor: "#0F62FE",
  },
  // Baidu Qianfan Coding Plan
  "baidu-qianfan-coding-plan": {
    websiteUrl: "https://cloud.baidu.com/product/qianfan_modelbuilder",
    apiKeyUrl:
      "https://console.bce.baidu.com/qianfan/ais/console/applicationConsole/application",
    icon: "baidu",
    iconColor: "#2932E1",
  },
  // Bailian
  bailian: {
    websiteUrl: "https://bailian.console.aliyun.com",
    icon: "bailian",
    iconColor: "#624AFF",
  },
  // Bailian For Coding
  "bailian-for-coding": {
    websiteUrl: "https://bailian.console.aliyun.com",
    icon: "bailian",
    iconColor: "#624AFF",
  },
  // Kimi
  kimi: {
    websiteUrl: "https://platform.kimi.com?aff=cc-switch",
    icon: "kimi",
    iconColor: "#6366F1",
  },
  // Kimi For Coding
  "kimi-for-coding": {
    websiteUrl: "https://www.kimi.com/code/?aff=cc-switch",
    icon: "kimi",
    iconColor: "#6366F1",
  },
  // StepFun
  stepfun: {
    icon: "stepfun",
  },
  // StepFun en
  "stepfun-en": {
    websiteUrl: "https://platform.stepfun.ai/step-plan",
    apiKeyUrl: "https://platform.stepfun.ai/interface-key",
    icon: "stepfun",
    iconColor: "#16D6D2",
  },
  // ModelScope
  modelscope: {
    websiteUrl: "https://modelscope.cn",
    icon: "modelscope",
    iconColor: "#624AFF",
  },
  // KAT-Coder
  "kat-coder": {
    websiteUrl: "https://console.streamlake.ai",
    apiKeyUrl: "https://console.streamlake.ai/console/api-key",
    icon: "catcoder",
  },
  // Longcat
  longcat: {
    websiteUrl: "https://longcat.chat/platform",
    apiKeyUrl: "https://longcat.chat/platform/api_keys",
    icon: "longcat",
    iconColor: "#29E154",
  },
  // MiniMax
  minimax: {
    websiteUrl: "https://platform.minimaxi.com",
    apiKeyUrl: "https://platform.minimaxi.com/subscribe/coding-plan",
    partnerPromotionKey: "minimax_cn",
    icon: "minimax",
    iconColor: "#FF6B6B",
  },
  // MiniMax en
  "minimax-en": {
    websiteUrl: "https://platform.minimax.io",
    apiKeyUrl: "https://platform.minimax.io/subscribe/coding-plan",
    partnerPromotionKey: "minimax_en",
    icon: "minimax",
    iconColor: "#FF6B6B",
  },
  // BaiLing
  bailing: {
    websiteUrl: "https://alipaytbox.yuque.com/sxs0ba/ling/get_started",
  },
  // AiHubMix
  aihubmix: {
    websiteUrl: "https://aihubmix.com",
  },
  // CherryIN
  cherryin: {
    websiteUrl: "https://open.cherryin.ai",
    apiKeyUrl: "https://open.cherryin.ai/console/token",
    icon: "cherryin",
  },
  // SiliconFlow
  siliconflow: {
    websiteUrl: "https://siliconflow.cn",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    icon: "siliconflow",
    iconColor: "#6E29F6",
  },
  // SiliconFlow en
  "siliconflow-en": {
    websiteUrl: "https://siliconflow.com",
    apiKeyUrl: "https://cloud.siliconflow.cn/i/YflgU2Ve",
    isPartner: true,
    partnerPromotionKey: "siliconflow",
    icon: "siliconflow",
    iconColor: "#000000",
  },
  // DMXAPI
  dmxapi: {
    websiteUrl: "https://www.dmxapi.cn",
    isPartner: true,
    partnerPromotionKey: "dmxapi",
  },
  // PackyCode
  packycode: {
    websiteUrl: "https://www.packyapi.com",
    apiKeyUrl: "https://www.packyapi.com/register?aff=cc-switch",
    isPartner: true,
    partnerPromotionKey: "packycode",
    icon: "packycode",
  },
  // APIKEY.FUN
  "apikey-fun": {
    websiteUrl: "https://apikey.fun",
    apiKeyUrl: "https://apikey.fun/register?aff=CCSwitch",
    isPartner: true,
    partnerPromotionKey: "apikeyfun",
    icon: "apikeyfun",
  },
  // APINebula
  apinebula: {
    websiteUrl: "https://apinebula.com",
    apiKeyUrl: "https://apinebula.com/02rw5X",
    isPartner: true,
    partnerPromotionKey: "apinebula",
    icon: "apinebula",
  },
  // AtlasCloud
  atlascloud: {
    websiteUrl: "https://www.atlascloud.ai/console/coding-plan",
    apiKeyUrl: "https://www.atlascloud.ai/console/coding-plan",
    isPartner: true,
    partnerPromotionKey: "atlascloud",
    icon: "atlascloud",
  },
  // SudoCode
  sudocode: {
    websiteUrl: "https://sudocode.chat",
    apiKeyUrl:
      "https://sudocode.chat/register?utm_source=ccswitch&utm_medium=partner",
    isPartner: true,
    partnerPromotionKey: "sudocode",
    icon: "sudocode",
  },
  // ClaudeAPI
  claudeapi: {
    websiteUrl: "https://claudeapi.com",
    apiKeyUrl: "https://console.claudeapi.com/register?aff=pCLD",
    isPartner: true,
    partnerPromotionKey: "claudeapi",
    icon: "claudeapi",
  },
  // Code0
  code0: {
    websiteUrl: "https://code0.ai",
    apiKeyUrl: "https://code0.ai/agent/register/B2XHxGjGmRvqgznY",
    isPartner: true,
    partnerPromotionKey: "code0",
    icon: "code0",
  },
  // NekoCode
  nekocode: {
    websiteUrl: "https://nekocode.ai",
    apiKeyUrl: "https://nekocode.ai?aff=CCSWITCH",
    isPartner: true,
    partnerPromotionKey: "nekocode",
    icon: "nekocode",
  },
  // ClaudeCN
  claudecn: {
    websiteUrl: "https://claudecn.top",
    apiKeyUrl: "https://claudecn.top/register?aff=ccswitch",
    isPartner: true,
    partnerPromotionKey: "claudecn",
    icon: "claudecn",
  },
  // RunAPI
  runapi: {
    websiteUrl: "https://runapi.co",
    apiKeyUrl: "https://runapi.co",
    isPartner: true,
    partnerPromotionKey: "runapi",
    icon: "runapi",
  },
  // RelaxyCode
  relaxycode: {
    websiteUrl: "https://www.relaxycode.com",
    apiKeyUrl: "https://www.relaxycode.com/register",
    icon: "relaxcode",
  },
  // Cubence
  cubence: {
    websiteUrl: "https://cubence.com",
    apiKeyUrl: "https://cubence.com/signup?code=CCSWITCH&source=ccs",
    isPartner: true,
    partnerPromotionKey: "cubence",
    icon: "cubence",
    iconColor: "#000000",
  },
  // AIGoCode
  aigocode: {
    websiteUrl: "https://aigocode.com",
    apiKeyUrl: "https://aigocode.com/invite/CC-SWITCH",
    isPartner: true,
    partnerPromotionKey: "aigocode",
    icon: "aigocode",
    iconColor: "#5B7FFF",
  },
  // RightCode
  rightcode: {
    websiteUrl: "https://www.right.codes",
    apiKeyUrl: "https://www.right.codes/register?aff=CCSWITCH",
    isPartner: true,
    partnerPromotionKey: "rightcode",
    icon: "rc",
    iconColor: "#E96B2C",
  },
  // AICodeMirror
  aicodemirror: {
    websiteUrl: "https://www.aicodemirror.com",
    apiKeyUrl: "https://www.aicodemirror.com/register?invitecode=9915W3",
    isPartner: true,
    partnerPromotionKey: "aicodemirror",
    icon: "aicodemirror",
    iconColor: "#000000",
  },
  // CrazyRouter
  crazyrouter: {
    websiteUrl: "https://www.crazyrouter.com",
    apiKeyUrl: "https://www.crazyrouter.com/register?aff=OZcm&ref=cc-switch",
    isPartner: true,
    partnerPromotionKey: "crazyrouter",
    icon: "crazyrouter",
    iconColor: "#000000",
  },
  // SSSAiCode
  sssaicode: {
    websiteUrl: "https://sssaicodeapi.com",
    apiKeyUrl: "https://sssaicodeapi.com/register?ref=DCP0SM",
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
    isPartner: true,
    partnerPromotionKey: "ucloud",
    icon: "ucloud",
    iconColor: "#000000",
  },
  // Micu
  micu: {
    websiteUrl: "https://www.micuapi.ai",
    apiKeyUrl: "https://www.micuapi.ai/register?aff=aOYQ",
    isPartner: true,
    partnerPromotionKey: "micu",
    icon: "micu",
    iconColor: "#000000",
  },
  // ETok.ai
  "etok-ai": {
    websiteUrl: "https://etok.ai",
    apiKeyUrl: "https://etok.ai",
    isPartner: true,
    partnerPromotionKey: "etok",
    icon: "etok",
    iconColor: "#000000",
  },
  // E-FlowCode
  "e-flowcode": {
    websiteUrl: "https://e-flowcode.cc",
    apiKeyUrl: "https://e-flowcode.cc",
    icon: "eflowcode",
    iconColor: "#000000",
  },
  // OpenRouter
  openrouter: {
    websiteUrl: "https://openrouter.ai",
    apiKeyUrl: "https://openrouter.ai/keys",
    icon: "openrouter",
  },
  // TheRouter
  therouter: {
    websiteUrl: "https://therouter.ai",
    apiKeyUrl: "https://dashboard.therouter.ai",
  },
  // Novita AI
  "novita-ai": {
    websiteUrl: "https://novita.ai",
    apiKeyUrl: "https://novita.ai",
    icon: "novita",
    iconColor: "#000000",
  },
  // GitHub Copilot
  "github-copilot": {
    websiteUrl: "https://github.com/features/copilot",
    icon: "github",
    iconColor: "#000000",
  },
  // Codex
  codex: {
    websiteUrl: "https://openai.com/chatgpt/pricing",
    icon: "openai",
    iconColor: "#000000",
  },
  // Nvidia
  nvidia: {
    websiteUrl: "https://build.nvidia.com",
    apiKeyUrl: "https://build.nvidia.com/settings/api-keys",
    icon: "nvidia",
    iconColor: "#000000",
  },
  // PIPELLM
  pipellm: {
    websiteUrl: "https://code.pipellm.ai",
    apiKeyUrl: "https://code.pipellm.ai/login?ref=uvw650za",
    icon: "pipellm",
  },
  // Xiaomi MiMo
  "xiaomi-mimo": {
    websiteUrl: "https://platform.xiaomimimo.com",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/api-keys",
    icon: "xiaomimimo",
    iconColor: "#000000",
  },
  // Xiaomi MiMo Token Plan (China)
  "xiaomi-mimo-token-plan-china": {
    websiteUrl: "https://platform.xiaomimimo.com/#/token-plan",
    apiKeyUrl: "https://platform.xiaomimimo.com/#/console/plan-manage",
    icon: "xiaomimimo",
    iconColor: "#000000",
  },
  // AWS Bedrock
  "aws-bedrock": {
    websiteUrl: "https://aws.amazon.com/bedrock/",
    icon: "aws",
    iconColor: "#FF9900",
  },
} as const satisfies Record<string, VendorMeta>;
