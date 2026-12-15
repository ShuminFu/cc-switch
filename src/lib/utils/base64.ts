/**
 * 把 URL-safe Base64（RFC 4648 §5）归一到 `atob` 认识的标准字母表，
 * 并还原被 URL 解析吃掉的 `+`（会变成空格）。
 *
 * 标准 Base64 的字母表里不存在 `-` 与 `_`，因此这两条替换不会误伤标准输入。
 *
 * ⚠️ 这里必须与后端 `deeplink/utils.rs::decode_base64_param` 的语义保持一致。
 * 后端依次尝试 STANDARD / STANDARD_NO_PAD / URL_SAFE / URL_SAFE_NO_PAD 四种引擎；
 * 前端若只认标准字母表，同一条链接就会出现「确认框显示不透明 Base64 或空列表、
 * 后端却解码并保存了真实内容」的错位——即用户在看不见 payload 的情况下点了确认。
 */
function toStandardBase64Alphabet(value: string): string {
  return value.replace(/ /g, "+").replace(/-/g, "+").replace(/_/g, "/");
}

function trimOuterLineBreaks(value: string): string {
  return value.replace(/^[\r\n]+|[\r\n]+$/g, "");
}

export type Base64DecodeResult = { ok: true; text: string } | { ok: false };

/**
 * The one decoder for deep-link payloads (CCS-044): config, MCP servers,
 * prompt content and usage scripts all go through it, so the confirmation
 * dialog shows exactly what the backend (`decode_base64_param`) will store.
 *
 * Same normalisation as the backend: CR/LF removed, a `+` that URL decoding
 * turned into a space restored, URL-safe `-`/`_` mapped to the standard
 * alphabet, padding optional. Anything that is not valid Base64 or not valid
 * UTF-8 returns `{ ok: false }`; callers show an error state and never fall
 * back to the raw input.
 */
export function decodeBase64Text(input: string): Base64DecodeResult {
  const normalized = toStandardBase64Alphabet(
    trimOuterLineBreaks(input).replace(/[\r\n]/g, ""),
  ).replace(/=+$/, "");
  if (!/^[A-Za-z0-9+/]*$/.test(normalized) || normalized.length % 4 === 1) {
    return { ok: false };
  }
  const padded = normalized + "=".repeat((4 - (normalized.length % 4)) % 4);
  try {
    const binary = atob(padded);
    const bytes = Uint8Array.from(binary, (c) => c.codePointAt(0) ?? 0);
    return {
      ok: true,
      text: new TextDecoder("utf-8", { fatal: true }).decode(bytes),
    };
  } catch {
    return { ok: false };
  }
}
