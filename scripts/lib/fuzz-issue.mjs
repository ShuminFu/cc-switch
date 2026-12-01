/**
 * CA-03: issue body for a nightly fuzz crash. The minimized input (from
 * `cargo fuzz tmin`) is attached inline as base64 when it is small, so the
 * issue alone reproduces the crash; the run's artifact has every file.
 */
import fs from "node:fs";
import path from "node:path";

export const INLINE_LIMIT = 4096;

/** Pick the input to show: minimized first, then the newest crash/oom/timeout. */
export function pickInput(names) {
  const order = [
    "minimized-from-",
    "crash-",
    "oom-",
    "timeout-",
    "leak-",
    "slow-unit-",
  ];
  for (const prefix of order) {
    const hit = names.filter((n) => n.startsWith(prefix)).sort();
    if (hit.length) return hit[hit.length - 1];
  }
  return null;
}

export function issueTitle(target) {
  return `Fuzz crash: ${target}`;
}

/** Markdown body. `files` = [{ name, bytes: Buffer }]. */
export function crashIssueBody({ target, files, runUrl, sha }) {
  const chosen = pickInput(files.map((f) => f.name));
  const input = files.find((f) => f.name === chosen);
  const lines = [
    `The nightly fuzz run found an input that crashes \`${target}\`.`,
    "",
    `- Run: ${runUrl}`,
    `- Commit: \`${sha}\``,
    `- Artifact: \`fuzz-crash-${target}\` (every file below)`,
    `- Files: ${files.map((f) => `\`${f.name}\` (${f.bytes.length} B)`).join(", ") || "none"}`,
    "",
  ];
  if (input) {
    lines.push(`### Input \`${input.name}\``, "");
    if (input.bytes.length <= INLINE_LIMIT) {
      lines.push(
        "Reproduce (the input is inlined as base64):",
        "",
        "```bash",
        `base64 -d > crash.bin <<'EOF'`,
        input.bytes
          .toString("base64")
          .replace(/.{1,76}/g, "$&\n")
          .trimEnd(),
        "EOF",
        `cd src-tauri && cargo +nightly fuzz run ${target} ../crash.bin`,
        "```",
      );
    } else {
      lines.push(
        `Too large to inline (${input.bytes.length} B > ${INLINE_LIMIT} B); download the artifact and run \`cargo +nightly fuzz run ${target} <file>\`.`,
      );
    }
  }
  lines.push(
    "",
    "Fix the crash, add the input to the target's corpus or a unit test, and close this issue.",
  );
  return lines.join("\n") + "\n";
}

/** Read every file of an artifacts directory. */
export function readArtifacts(dir) {
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .filter((n) => fs.statSync(path.join(dir, n)).isFile())
    .map((name) => ({ name, bytes: fs.readFileSync(path.join(dir, name)) }));
}
