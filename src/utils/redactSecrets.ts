/**
 * Display-time redaction of credentials in free text (FEAT-05). Patterns
 * mirror `proxy::redact` on the backend: API keys, bearer tokens, AWS keys,
 * `KEY=value` env assignments and JSON fields whose name looks secret.
 */
const MASK = "••••";

const PATTERNS: Array<
  [RegExp, (match: string, ...groups: string[]) => string]
> = [
  // Provider API keys: sk-..., sk-ant-..., xai-..., AIza...
  [
    /\b(sk-(?:ant-|proj-)?|xai-|AIza)[A-Za-z0-9_-]{8,}/g,
    (_m, prefix) => `${prefix}${MASK}`,
  ],
  // AWS access key ids
  [/\b(AKIA|ASIA)[A-Z0-9]{12,}\b/g, (_m, prefix) => `${prefix}${MASK}`],
  // Authorization: Bearer <token>
  [/\b(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}/gi, (_m, prefix) => `${prefix}${MASK}`],
  // KEY=value / KEY: value for secret-looking names (env files, shell)
  [
    /\b([A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD)[A-Z0-9_]*)(\s*[=:]\s*)(["']?)[^\s"']{4,}\3/g,
    (_m, name, sep, quote) => `${name}${sep}${quote}${MASK}${quote}`,
  ],
  // "api_key": "value" in JSON
  [
    /("[\w-]*(?:key|token|secret|password)[\w-]*"\s*:\s*")[^"]{4,}(")/gi,
    (_m, head, tail) => `${head}${MASK}${tail}`,
  ],
];

export function redactSecrets(text: string): string {
  return PATTERNS.reduce(
    (acc, [pattern, replace]) =>
      acc.replace(pattern, (...args) =>
        replace(...(args as [string, ...string[]])),
      ),
    text,
  );
}
