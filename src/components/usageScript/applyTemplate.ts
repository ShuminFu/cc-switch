import type { UsageScript } from "@/types";
import { TEMPLATE_TYPES } from "@/config/constants";
import { detectCodingPlanProvider } from "@/config/codingPlanProviders";

/**
 * REF-16: the script after switching to a preset template — sets the preset
 * code and clears the credential overrides the new template does not use.
 */
export function applyTemplateToScript(
  script: UsageScript,
  presetName: string,
  preset: string,
  providerBaseUrl: string | undefined,
): UsageScript {
  if (presetName === TEMPLATE_TYPES.CUSTOM) {
    // 自定义模板没有凭证输入框：清空显式覆盖值后，测试与真实查询
    // 都会在后端回退到供应商配置（Provider::resolve_usage_credentials），
    // 与下方“支持的变量”区域展示的 {{apiKey}}/{{baseUrl}} 取值一致。
    return {
      ...script,
      code: preset,
      apiKey: undefined,
      baseUrl: undefined,
      accessToken: undefined,
      userId: undefined,
    };
  } else if (presetName === TEMPLATE_TYPES.GENERAL) {
    return {
      ...script,
      code: preset,
      accessToken: undefined,
      userId: undefined,
    };
  } else if (presetName === TEMPLATE_TYPES.NEW_API) {
    return {
      ...script,
      code: preset,
      apiKey: undefined,
    };
  } else if (presetName === TEMPLATE_TYPES.GITHUB_COPILOT) {
    // Copilot 模板不需要脚本和凭证，使用专用 API
    return {
      ...script,
      code: "",
      apiKey: undefined,
      baseUrl: undefined,
      accessToken: undefined,
      userId: undefined,
    };
  } else if (presetName === TEMPLATE_TYPES.TOKEN_PLAN) {
    // Coding Plan 模板不需要脚本，使用 Rust 原生查询
    const autoDetected = detectCodingPlanProvider(providerBaseUrl);
    const provider = script.codingPlanProvider || autoDetected || "kimi";
    // ZenMux 保留手填 baseUrl/apiKey；火山保留账号 AK/SK；智谱团队保留组织/项目 ID；其余清除。
    const isZenMux = provider === "zenmux";
    const isVolcengine = provider === "volcengine";
    const isZhipuTeam = provider === "zhipu_team";
    return {
      ...script,
      code: "",
      apiKey: isZenMux ? script.apiKey : undefined,
      baseUrl: isZenMux ? script.baseUrl : undefined,
      accessToken: undefined,
      userId: undefined,
      accessKeyId: isVolcengine ? script.accessKeyId : undefined,
      secretAccessKey: isVolcengine ? script.secretAccessKey : undefined,
      teamOrganizationId: isZhipuTeam ? script.teamOrganizationId : undefined,
      teamProjectId: isZhipuTeam ? script.teamProjectId : undefined,
      codingPlanProvider: provider,
    };
  } else if (presetName === TEMPLATE_TYPES.BALANCE) {
    // 官方余额查询模板不需要脚本，使用 Rust 原生查询
    return {
      ...script,
      code: "",
      apiKey: undefined,
      baseUrl: undefined,
      accessToken: undefined,
      userId: undefined,
    };
  } else if (presetName === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION) {
    // 官方订阅额度查询不需要脚本，使用 CLI/OAuth 凭据
    return {
      ...script,
      code: "",
      apiKey: undefined,
      baseUrl: undefined,
      accessToken: undefined,
      userId: undefined,
    };
  }

  return script;
}
