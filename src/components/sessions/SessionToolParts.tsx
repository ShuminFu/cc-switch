import { useTranslation } from "react-i18next";
import { FileDiff, SquareTerminal, Wrench } from "lucide-react";
import { cn } from "@/lib/utils";
import { diffLines, withContext, type DiffRow } from "@/lib/lineDiff";
import { redactSecrets } from "@/utils/redactSecrets";
import type { MessagePart } from "@/types/generated/MessagePart";
import { highlightText } from "./utils";

type ToolCall = Extract<MessagePart, { type: "toolCall" }>;
export type ToolResult = Extract<MessagePart, { type: "toolResult" }>;

const COMMAND_TOOLS = new Set([
  "bash",
  "shell",
  "shell_command",
  "exec_command",
  "local_shell",
]);

const str = (v: unknown): string | undefined =>
  typeof v === "string" ? v : undefined;

const field = (input: unknown, key: string): unknown =>
  input && typeof input === "object"
    ? (input as Record<string, unknown>)[key]
    : undefined;

/** Shell command of a Bash / Codex shell call. */
export function commandOf(call: ToolCall): string | undefined {
  if (!COMMAND_TOOLS.has(call.name.toLowerCase())) return undefined;
  const cmd = field(call.input, "command") ?? field(call.input, "cmd");
  if (typeof cmd === "string") return cmd;
  if (Array.isArray(cmd)) {
    const argv = cmd.filter((a): a is string => typeof a === "string");
    // ["bash", "-lc", "<script>"] → the script.
    if (argv.length === 3 && argv[0].endsWith("sh") && argv[1].startsWith("-"))
      return argv[2];
    return argv.join(" ");
  }
  return undefined;
}

interface FileEdit {
  path: string;
  rows: DiffRow[];
}

/** Diff rows of an Edit / MultiEdit / Write call. */
export function editsOf(call: ToolCall): FileEdit | undefined {
  const path =
    str(field(call.input, "file_path")) ?? str(field(call.input, "path")) ?? "";
  if (call.name === "Edit") {
    const before = str(field(call.input, "old_string"));
    const after = str(field(call.input, "new_string"));
    if (before === undefined || after === undefined) return undefined;
    return { path, rows: withContext(diffLines(before, after), 3) };
  }
  if (call.name === "MultiEdit") {
    const edits = field(call.input, "edits");
    if (!Array.isArray(edits)) return undefined;
    const rows: DiffRow[] = [];
    edits.forEach((e, i) => {
      if (i > 0) rows.push({ type: "skip", count: 0 });
      rows.push(
        ...withContext(
          diffLines(
            str(field(e, "old_string")) ?? "",
            str(field(e, "new_string")) ?? "",
          ),
          3,
        ),
      );
    });
    return { path, rows };
  }
  if (call.name === "Write") {
    const content = str(field(call.input, "content"));
    if (content === undefined) return undefined;
    return { path, rows: diffLines(null, content) };
  }
  if (call.name === "apply_patch") {
    const patch =
      str(field(call.input, "input")) ?? str(field(call.input, "patch"));
    if (patch === undefined) return undefined;
    // Codex patches are already diffs: colour them by line prefix.
    const rows: DiffRow[] = patch.split("\n").map((text) => ({
      type:
        text.startsWith("+") && !text.startsWith("+++")
          ? "add"
          : text.startsWith("-") && !text.startsWith("---")
            ? "del"
            : "same",
      text: /^[+\- ]/.test(text) ? text.slice(1) : text,
    }));
    return { path: "", rows };
  }
  return undefined;
}

function maskValue(v: unknown): unknown {
  if (typeof v === "string") return redactSecrets(v);
  if (Array.isArray(v)) return v.map(maskValue);
  if (v && typeof v === "object") {
    return Object.fromEntries(
      Object.entries(v as Record<string, unknown>).map(([k, x]) => [
        k,
        maskValue(x),
      ]),
    );
  }
  return v;
}

/** Display-time masking of every string inside the parts. */
export function maskParts(parts: MessagePart[]): MessagePart[] {
  return parts.map((p) => {
    switch (p.type) {
      case "text":
        return { ...p, text: redactSecrets(p.text) };
      case "toolCall":
        return { ...p, input: maskValue(p.input) };
      case "toolResult":
        return { ...p, output: redactSecrets(p.output) };
    }
  });
}

function DiffView({ rows }: { rows: DiffRow[] }) {
  return (
    <pre className="max-h-80 overflow-auto rounded border border-border/60 bg-background/60 p-2 font-mono text-[11px] leading-5">
      {rows.map((row, i) =>
        row.type === "skip" ? (
          <div key={i} className="text-muted-foreground">
            {row.count > 0 ? `@@ ${row.count} @@` : "…"}
          </div>
        ) : (
          <div
            key={i}
            data-diff={row.type}
            className={cn(
              row.type === "add" &&
                "bg-emerald-500/10 text-emerald-700 dark:text-emerald-400",
              row.type === "del" &&
                "bg-red-500/10 text-red-700 dark:text-red-400",
            )}
          >
            {row.type === "add" ? "+" : row.type === "del" ? "-" : " "}
            {row.text}
          </div>
        ),
      )}
    </pre>
  );
}

function ToolCallView({
  call,
  result,
}: {
  call: ToolCall;
  result?: ToolResult;
}) {
  const { t } = useTranslation();
  const edit = editsOf(call);
  const command = edit ? undefined : commandOf(call);
  const Icon = edit
    ? FileDiff
    : command !== undefined
      ? SquareTerminal
      : Wrench;
  return (
    <div
      className="rounded-md border border-border/70 bg-muted/30 p-2 text-xs"
      data-testid="session-tool-call"
    >
      <div className="mb-1 flex items-center gap-1.5 font-medium">
        <Icon className="size-3.5 text-muted-foreground" />
        <span>{call.name}</span>
        {edit?.path && (
          <span className="truncate font-mono text-muted-foreground">
            {edit.path}
          </span>
        )}
      </div>
      {edit && <DiffView rows={edit.rows} />}
      {command !== undefined && (
        <pre className="overflow-auto whitespace-pre-wrap rounded bg-background/60 p-2 font-mono text-[11px]">
          {"$ " + command}
          {result && (
            <span
              className={cn(
                "block mt-1 text-muted-foreground",
                result.isError && "text-red-600 dark:text-red-400",
              )}
            >
              {result.output}
            </span>
          )}
        </pre>
      )}
      {!edit && command === undefined && (
        <details>
          <summary className="cursor-pointer text-muted-foreground">
            {t("sessionManager.tools.input")}
          </summary>
          <pre className="mt-1 max-h-60 overflow-auto whitespace-pre-wrap font-mono text-[11px]">
            {JSON.stringify(call.input, null, 2)}
          </pre>
        </details>
      )}
    </div>
  );
}

interface SessionMessagePartsProps {
  parts: MessagePart[];
  /** Results of every call in the session, by call id. */
  results: Map<string, ToolResult>;
  searchQuery?: string;
}

/** AG-10: text, tool calls (diffs, commands with output) and results. */
export function SessionMessageParts({
  parts,
  results,
  searchQuery,
}: SessionMessagePartsProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 text-sm">
      {parts.map((part, i) => {
        if (part.type === "text") {
          return (
            <div
              key={i}
              className="whitespace-pre-wrap break-words [overflow-wrap:anywhere] leading-relaxed"
            >
              {searchQuery ? highlightText(part.text, searchQuery) : part.text}
            </div>
          );
        }
        if (part.type === "toolCall") {
          return (
            <ToolCallView
              key={i}
              call={part}
              result={part.id ? results.get(part.id) : undefined}
            />
          );
        }
        return (
          <details key={i} className="text-xs">
            <summary
              className={cn(
                "cursor-pointer text-muted-foreground",
                part.isError && "text-red-600 dark:text-red-400",
              )}
            >
              {part.isError
                ? t("sessionManager.tools.error")
                : t("sessionManager.tools.result")}
            </summary>
            <pre className="mt-1 max-h-60 overflow-auto whitespace-pre-wrap font-mono text-[11px]">
              {part.output}
            </pre>
          </details>
        );
      })}
    </div>
  );
}

/** Results by call id, for showing a command's output next to it. */
export function collectToolResults(
  messages: { parts?: MessagePart[] }[],
): Map<string, ToolResult> {
  const map = new Map<string, ToolResult>();
  for (const m of messages) {
    for (const p of m.parts ?? []) {
      if (p.type === "toolResult" && p.toolUseId) map.set(p.toolUseId, p);
    }
  }
  return map;
}
