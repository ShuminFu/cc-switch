/**
 * 声明式额度适配器（FEAT-15，第一阶段）。
 *
 * 用一份 JSON 规格（请求 + 字段路径映射）描述某家供应商的余额 / 额度接口，
 * 编译成现有用量脚本引擎（沙箱执行的 `{ request, extractor }` 脚本）可直接运行的
 * 代码，不再为每家供应商手写解析逻辑。`{{apiKey}}` / `{{baseUrl}}` 等占位符沿用
 * 脚本引擎的替换规则。
 */

export interface QuotaAdapterSpec {
  id: string;
  label: string;
  request: {
    url: string;
    method?: "GET" | "POST";
    headers?: Record<string, string>;
  };
  /** 字段路径，如 `data.balance_infos[0].total_balance` */
  mappings: {
    remaining?: string;
    total?: string;
    used?: string;
    planName?: string;
    /** 结果为 false / 0 时视为无效 */
    isValid?: string;
  };
  unit?: string;
  /** 数值字段统一乘以该系数（如分 → 元用 0.01） */
  scale?: number;
}

/** 按 `a.b[0].c` 形式的路径取值；路径不存在时返回 undefined */
export function getPath(value: unknown, path: string): unknown {
  const tokens = path.match(/[^.[\]]+/g) ?? [];
  let current: unknown = value;
  for (const token of tokens) {
    if (current === null || current === undefined) return undefined;
    if (typeof current !== "object") return undefined;
    current = (current as Record<string, unknown>)[token];
  }
  return current;
}

const SAFE_PATH = /^[A-Za-z0-9_.[\]]+$/;

/** 把规格编译成用量脚本（只拼接经过校验的路径与 JSON 字面量） */
export function compileQuotaAdapter(spec: QuotaAdapterSpec): string {
  for (const [field, path] of Object.entries(spec.mappings)) {
    if (path !== undefined && !SAFE_PATH.test(path)) {
      throw new Error(`Invalid path for ${field}: ${path}`);
    }
  }
  const request = {
    url: spec.request.url,
    method: spec.request.method ?? "GET",
    headers: spec.request.headers ?? {},
  };
  const scale = typeof spec.scale === "number" ? spec.scale : 1;
  return `({
  request: ${JSON.stringify(request, null, 2).replace(/\n/g, "\n  ")},
  extractor: function(response) {
    var get = function(obj, path) {
      var tokens = path.match(/[^.[\\]]+/g) || [];
      var cur = obj;
      for (var i = 0; i < tokens.length; i++) {
        if (cur === null || cur === undefined || typeof cur !== "object") return undefined;
        cur = cur[tokens[i]];
      }
      return cur;
    };
    var num = function(v) {
      var n = typeof v === "string" ? parseFloat(v) : v;
      return typeof n === "number" && isFinite(n) ? n * ${scale} : undefined;
    };
    var mappings = ${JSON.stringify(spec.mappings)};
    var result = { unit: ${JSON.stringify(spec.unit ?? "USD")} };
    if (mappings.remaining) result.remaining = num(get(response, mappings.remaining));
    if (mappings.total) result.total = num(get(response, mappings.total));
    if (mappings.used) result.used = num(get(response, mappings.used));
    if (mappings.planName) result.planName = get(response, mappings.planName);
    if (mappings.isValid) result.isValid = Boolean(get(response, mappings.isValid));
    return result;
  }
})`;
}

/** 首批声明式适配器（对应后端 balance.rs 中手写的三家，作为可替换性验证） */
export const QUOTA_ADAPTERS: QuotaAdapterSpec[] = [
  {
    id: "deepseek",
    label: "DeepSeek balance",
    request: {
      url: "https://api.deepseek.com/user/balance",
      headers: { Authorization: "Bearer {{apiKey}}" },
    },
    mappings: {
      remaining: "balance_infos[0].total_balance",
      isValid: "is_available",
    },
    unit: "CNY",
  },
  {
    id: "openrouter",
    label: "OpenRouter credits",
    request: {
      url: "https://openrouter.ai/api/v1/credits",
      headers: { Authorization: "Bearer {{apiKey}}" },
    },
    mappings: {
      total: "data.total_credits",
      used: "data.total_usage",
    },
    unit: "USD",
  },
  {
    id: "siliconflow",
    label: "SiliconFlow balance",
    request: {
      url: "https://api.siliconflow.cn/v1/user/info",
      headers: { Authorization: "Bearer {{apiKey}}" },
    },
    mappings: {
      remaining: "data.totalBalance",
      isValid: "status",
    },
    unit: "CNY",
  },
];
