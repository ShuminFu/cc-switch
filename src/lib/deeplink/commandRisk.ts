/**
 * Flags in an MCP stdio command that the deep-link confirmation highlights
 * (CCS-407): a shell / inline-script interpreter, and network-fetch patterns
 * such as `curl … | sh`.
 */
export interface CommandRisk {
  /** The command runs a shell or evaluates inline script code. */
  interpreter: boolean;
  /** The command line downloads something from the network. */
  networkFetch: boolean;
}

const SHELLS = new Set([
  "sh",
  "bash",
  "zsh",
  "dash",
  "ksh",
  "fish",
  "pwsh",
  "powershell",
  "cmd",
]);

/** Interpreters that are only risky with an inline-code flag. */
const INLINE_CODE_FLAGS: Record<string, string[]> = {
  node: ["-e", "--eval", "-p", "--print"],
  deno: ["eval"],
  bun: ["-e", "--eval"],
  python: ["-c"],
  python3: ["-c"],
  perl: ["-e", "-E"],
  ruby: ["-e"],
  php: ["-r"],
};

const NETWORK_FETCH =
  /\b(curl|wget|iwr|irm|invoke-webrequest|invoke-restmethod|downloadstring|downloadfile)\b|\|\s*(sh|bash|zsh|pwsh|powershell|iex)\b/i;

/** `/usr/bin/bash` → `bash`, `C:\\Windows\\cmd.exe` → `cmd`. */
export function executableName(command: string): string {
  const base = command.trim().split(/[\\/]/).pop() ?? "";
  return base.toLowerCase().replace(/\.(exe|cmd|bat|ps1)$/, "");
}

export function analyzeCommand(
  command: string | undefined,
  args: readonly string[] = [],
): CommandRisk {
  if (!command) return { interpreter: false, networkFetch: false };
  const exe = executableName(command);
  const inlineFlags = INLINE_CODE_FLAGS[exe];
  const interpreter =
    SHELLS.has(exe) ||
    (inlineFlags !== undefined && args.some((a) => inlineFlags.includes(a)));
  const networkFetch = [command, ...args].some((part) =>
    NETWORK_FETCH.test(part),
  );
  return { interpreter, networkFetch };
}
