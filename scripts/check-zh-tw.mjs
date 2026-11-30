#!/usr/bin/env node
// I18N-04: zh-TW catalogs must read as Taiwan Mandarin (wired into `pnpm check:i18n`).
//
// Flags, in `src/i18n/locales/zh-TW.json` and `src-tauri/locales/zh-TW.json`:
// - Simplified-only characters (e.g. 设, 这, 们) that slipped past conversion;
// - mainland vocabulary written in Traditional characters (e.g. 設置, 默認, 會話)
//   and the non-Taiwan variant characters OpenCC sometimes produces (e.g. 着, 裏);
//   each comes with the Taiwan form from the glossary in CONTRIBUTING.md.
//
// Legitimate uses go in ALLOWED_PHRASES (a longer phrase that contains a flagged
// term, allowed everywhere) or ALLOWLIST (one term in one key, with a reason).
//
// `node scripts/check-zh-tw.mjs` prints the problems and exits 1 if there are any.
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

const root = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "..");

export const CATALOGS = ["src/i18n/locales/zh-TW.json", "src-tauri/locales/zh-TW.json"];

// Characters that exist only in Simplified Chinese (their Traditional forms differ).
export const SIMPLIFIED_CHARS =
  "万与专业丢两严个临为么义书于产仅从仓仪们价优会传伪侧储关册写冲决况减凭击则刚创删别剥务动励势区华协单历压参发变叠号后吗听启员响唤团围图场坏块坚声处备复头夹奖实审对导将尔尝尽层属师带帮并广库应废开异弃弹强归当录彻径忆态总战户执扩扫护报拟择损换据掺携数断无旧时显晖暂术机杂权杠条来极构标样档检欢毁汇沟没浅测浏滚点热状独环现琐画监盖盘码础硅确离种积称稳窃筛签类紧约级纯线组细织终经绑结绘给络绝统继绪续缀缓编缩网联脚腾艺节荐获营补装见观规视览觉计订认让议讯记许设访证评识诊词试话询该详语误说请读调谈谱负责败账购贴费赖赠趋跃转轮软轻载较辅辑输达迁过运还这进远连迟适选逻遗邮释鉴钟钥钩钮链销锁锋错键长闭问间阅阈队阶际险随隐静页顶项顺须顾预领频题颜额风驱验骤";

// Mainland term (in Traditional characters) -> Taiwan form. Also non-Taiwan
// variant characters. Keep in sync with the glossary in CONTRIBUTING.md.
export const MAINLAND_TERMS = new Map([
  ["設置", "設定"],
  ["配置", "設定"],
  ["默認", "預設"],
  ["數據", "資料"],
  ["服務器", "伺服器"],
  ["網絡", "網路"],
  ["加載", "載入"],
  ["緩存", "快取"],
  ["賬號", "帳號"],
  ["賬戶", "帳號"],
  ["帳戶", "帳號"],
  ["登錄", "登入"],
  ["導入", "匯入"],
  ["導出", "匯出"],
  ["剪貼板", "剪貼簿"],
  ["字符", "字元 / 字串"],
  ["插件", "外掛"],
  ["文件夾", "資料夾"],
  ["視頻", "影片"],
  ["軟件", "軟體"],
  ["硬件", "硬體"],
  ["內存", "記憶體"],
  ["響應", "回應"],
  ["超時", "逾時"],
  ["令牌", "權杖"],
  ["會話", "工作階段"],
  ["鏈接", "連結"],
  ["域名", "網域"],
  ["端口", "連接埠"],
  ["協議", "協定"],
  ["菜單", "選單"],
  ["托盤", "系統匣"],
  ["當前", "目前"],
  ["自定義", "自訂"],
  ["激活", "啟用"],
  ["禁用", "停用"],
  ["調用", "呼叫"],
  ["異步", "非同步"],
  ["字段", "欄位"],
  ["數組", "陣列"],
  ["線程", "執行緒"],
  ["進程", "處理程序"],
  ["屏幕", "螢幕"],
  ["鼠標", "滑鼠"],
  ["質量", "品質"],
  ["信息", "資訊 / 訊息"],
  ["用戶", "使用者"],
  ["客戶端", "用戶端"],
  ["打開", "開啟"],
  ["點擊", "點選"],
  ["本地", "本機"],
  ["映射", "對應"],
  ["文本", "文字"],
  ["地址", "位址"],
  ["創建", "建立"],
  ["刷新", "重新整理"],
  ["添加", "新增"],
  ["搜索", "搜尋"],
  ["獲取", "取得"],
  ["卸載", "解除安裝"],
  ["粘貼", "貼上"],
  ["優化", "最佳化"],
  ["支持", "支援"],
  ["實時", "即時"],
  ["在線", "線上"],
  ["列表", "清單"],
  ["重啟", "重新啟動"],
  ["退出", "結束"],
  ["發送", "傳送"],
  ["轉發", "轉送"],
  ["中轉", "中繼"],
  ["充值", "儲值"],
  ["套餐", "方案"],
  ["憑據", "憑證"],
  ["跳轉", "前往"],
  ["熔斷", "斷路器"],
  ["兜底", "備援"],
  ["透傳", "直接轉送"],
  ["回滾", "復原"],
  ["重定向", "重新導向"],
  ["下劃線", "底線"],
  ["批處理", "批次"],
  ["只讀", "唯讀"],
  ["標識", "識別碼"],
  ["封禁", "封鎖"],
  ["校驗", "驗證"],
  // OpenCC (s2twp) over-conversions
  ["許可權", "權限"],
  ["全域性", "全域"],
  ["後設資料", "中繼資料"],
  ["指令碼", "腳本"],
  ["佔位符", "預留位置"],
  // variant characters: Taiwan uses 著 / 裡 / 為 / 啟 / 線 / 眾 / 群 / 台
  ["着", "著"],
  ["裏", "裡"],
  ["爲", "為"],
  ["啓", "啟"],
  ["綫", "線"],
  ["衆", "眾"],
  ["羣", "群"],
  ["臺", "台"],
]);

// Phrases that contain a flagged term but are correct Taiwan usage.
export const ALLOWED_PHRASES = [
  "登錄檔", // Windows registry
  "登錄表", // a registry (lookup table) of models
  "響應式", // responsive (web) design
  "用戶端", // client (Taiwan form of 客戶端)
];

// One flagged term in one entry, with the reason it is fine there.
export const ALLOWLIST = [
  {
    file: "src/i18n/locales/zh-TW.json",
    key: "settings.claudeConfigDirDescription",
    term: "內存",
    reason: "「目錄內存放」= 目錄內 + 存放, not 內存 (memory)",
  },
];

function flatten(obj, prefix = "", out = new Map()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) flatten(v, key, out);
    else if (typeof v === "string") out.set(key, v);
  }
  return out;
}

/** Problems in one string: [{ term, suggestion }]. `allowed` lists terms allowed here. */
export function findIssues(value, allowed = []) {
  let text = value;
  for (const phrase of ALLOWED_PHRASES) text = text.split(phrase).join("　");
  const issues = [];
  for (const [term, suggestion] of MAINLAND_TERMS) {
    if (text.includes(term) && !allowed.includes(term)) issues.push({ term, suggestion });
  }
  const seen = new Set();
  for (const ch of text) {
    if (SIMPLIFIED_CHARS.includes(ch) && !seen.has(ch) && !allowed.includes(ch)) {
      seen.add(ch);
      issues.push({ term: ch, suggestion: "Traditional form" });
    }
  }
  return issues;
}

/** Problems in one catalog object; `file` is its path relative to the repo root. */
export function checkCatalog(file, catalog) {
  const problems = [];
  for (const [key, value] of flatten(catalog)) {
    const allowed = ALLOWLIST.filter((a) => a.file === file && a.key === key).map((a) => a.term);
    for (const { term, suggestion } of findIssues(value, allowed)) {
      problems.push(`${file} "${key}": "${term}" -> ${suggestion}`);
    }
  }
  return problems;
}

/** Allowlist entries that no longer match anything (so they can be removed). */
export function staleAllowlist(catalogs) {
  return ALLOWLIST.filter((a) => {
    const value = flatten(catalogs[a.file] ?? {}).get(a.key);
    return value === undefined || !value.includes(a.term);
  }).map((a) => `ALLOWLIST entry for ${a.file} "${a.key}" ("${a.term}") no longer matches; remove it`);
}

export function check() {
  const catalogs = {};
  const problems = [];
  for (const file of CATALOGS) {
    catalogs[file] = JSON.parse(fs.readFileSync(path.join(root, file), "utf8"));
    problems.push(...checkCatalog(file, catalogs[file]));
  }
  problems.push(...staleAllowlist(catalogs));
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  const problems = check();
  if (problems.length) {
    console.error(
      `zh-TW wording problems (I18N-04). Use the Taiwan form from the glossary in CONTRIBUTING.md, ` +
        `or add a legitimate use to ALLOWED_PHRASES / ALLOWLIST in scripts/check-zh-tw.mjs:\n  ${problems.join("\n  ")}`,
    );
    process.exit(1);
  }
  console.log("zh-TW check passed");
}
