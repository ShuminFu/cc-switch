/**
 * 将常见的中文/全角/弯引号统一为 ASCII 引号，以避免 TOML 解析失败。
 * - 双引号：” “ „ ‟ ＂ → "
 * - 单引号：’ ‘ ＇ → '
 * 保守起见，不替换书名号/角引号（《》、「」等），避免误伤内容语义。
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

/**
 * 专用于 TOML 文本的归一化；目前等同于 normalizeQuotes，后续可扩展（如空白、行尾等）。
 */
export const normalizeTomlText = (text: string): string =>
  normalizeQuotes(text);

/** 将 CRLF / 单独的 CR 行尾统一为 LF。 */
export const normalizeEol = (text: string): string =>
  text.replace(/\r\n?/g, "\n");

/**
 * 判断编辑器内容是否与上次读取/保存的快照不同（只用于比较，不改写保存内容）。
 * CodeMirror 总是以 "\n" 连接各行：CRLF 文件被编辑后会变成 LF，
 * 若直接比较原始字符串，即使撤销修改也会一直显示为未保存。
 */
export const isTextDirty = (current: string, saved: string): boolean =>
  normalizeEol(current) !== normalizeEol(saved);
