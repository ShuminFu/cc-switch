import { parse as parseToml } from "smol-toml";

const CURLY_QUOTE_PATTERN = /[“”„‟＂‘’＇]/;

/**
 * 将常见的中文/全角/弯引号统一为 ASCII 引号，以避免 TOML 解析失败。
 * - 双引号：” “ „ ‟ ＂ → "
 * - 单引号：’ ‘ ＇ → '
 * 保守起见，不替换书名号/角引号（《》、「」等），避免误伤内容语义。
 *
 * 注意：这是无条件替换，会改写字符串值内部的弯引号。TOML 文本请使用
 * {@link normalizeTomlText}。
 */
export const normalizeQuotes = (text: string): string => {
  if (!text) return text;
  return (
    text
      // 双引号族 → "
      .replace(/[“”„‟＂]/g, '"')
      // 单引号族 → '
      .replace(/[‘’＇]/g, "'")
  );
};

const parsesAsToml = (text: string): boolean => {
  try {
    parseToml(text);
    return true;
  } catch {
    return false;
  }
};

/**
 * 专用于 TOML 文本的弯引号修复（解析感知）：
 * - 不含弯引号，或原文已能解析（弯引号只出现在字符串值里，如
 *   `developer_instructions = "请用“简体中文”回答"`）→ 原样返回；
 * - 原文无法解析、而替换后能解析（弯引号被当作定界符，如 `model = “gpt-5”`）
 *   → 返回替换后的文本；
 * - 两者都无法解析 → 原样返回，交给上层报错。
 */
export const normalizeTomlText = (text: string): string => {
  if (!text || !CURLY_QUOTE_PATTERN.test(text)) return text;
  if (parsesAsToml(text)) return text;
  const normalized = normalizeQuotes(text);
  return parsesAsToml(normalized) ? normalized : text;
};
