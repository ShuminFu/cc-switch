import type { SessionMessage, SessionMeta } from "@/types";

export interface SessionMarkdownLabels {
  appLabel: string;
  projectDir: string;
  createdAt: string;
  lastActive: string;
  roleLabel: (role: string) => string;
}

const MAX_EXPORT_FILE_NAME_LENGTH = 80;
const MAX_PROVIDER_SLUG_LENGTH = 24;

const toIsoTime = (ts: number | undefined): string | undefined => {
  if (typeof ts !== "number" || !Number.isFinite(ts) || ts <= 0) {
    return undefined;
  }
  const date = new Date(ts);
  return Number.isNaN(date.getTime()) ? undefined : date.toISOString();
};

const longestBacktickRun = (text: string): number => {
  let longest = 0;
  let current = 0;
  for (const char of text) {
    current = char === "`" ? current + 1 : 0;
    if (current > longest) longest = current;
  }
  return longest;
};

const singleLine = (text: string) => text.replace(/\s+/g, " ").trim();

const inlineCode = (text: string) => {
  const fence = "`".repeat(longestBacktickRun(text) + 1);
  const pad = text.startsWith("`") || text.endsWith("`") ? " " : "";
  return `${fence}${pad}${text}${pad}${fence}`;
};

/**
 * Start and end markers of the CommonMark HTML blocks (types 1-5) that do not
 * end at a blank line but only at a line holding their end marker.
 */
const HTML_BLOCKS_UNTIL_END_MARKER: ReadonlyArray<
  readonly [start: RegExp, end: RegExp]
> = [
  [
    /^ {0,3}<(?:script|pre|style|textarea)(?:[\s>]|$)/i,
    /<\/(?:script|pre|style|textarea)>/i,
  ],
  [/^ {0,3}<!--/, /-->/],
  [/^ {0,3}<\?/, /\?>/],
  [/^ {0,3}<![A-Za-z]/, />/],
  [/^ {0,3}<!\[CDATA\[/, /\]\]>/],
];

const hasUnterminatedHtmlBlock = (content: string) => {
  let end: RegExp | null = null;
  // CommonMark line endings: LF, CRLF and a lone CR (e.g. terminal progress output)
  for (const line of content.split(/\r\n?|\n/)) {
    if (!end) {
      end =
        HTML_BLOCKS_UNTIL_END_MARKER.find(([start]) => start.test(line))?.[1] ??
        null;
    }
    if (end?.test(line)) end = null;
  }
  return end !== null;
};

/**
 * Message content is Markdown already and is emitted as is, unless it holds a
 * code-fence marker or an HTML block (`<!--`, `<script>`, `<pre>`, …) left
 * open: either would otherwise swallow every following heading, so such
 * content goes into a fence longer than any backtick run inside it.
 */
const formatMessageContent = (content: string) => {
  if (
    !content.includes("```") &&
    !content.includes("~~~") &&
    !hasUnterminatedHtmlBlock(content)
  ) {
    return content;
  }
  const fence = "`".repeat(Math.max(3, longestBacktickRun(content) + 1));
  return `${fence}\n${content}\n${fence}`;
};

const getSessionExportTitle = (session: SessionMeta) =>
  [session.title, session.summary, session.sessionId]
    .map((value) => singleLine(value ?? ""))
    .find(Boolean) ?? session.sessionId;

/** Renders a session transcript as a standalone Markdown document. */
export const buildSessionMarkdown = (
  session: SessionMeta,
  messages: SessionMessage[],
  labels: SessionMarkdownLabels,
): string => {
  const metadata = [`- ${labels.appLabel} · ${inlineCode(session.sessionId)}`];
  const projectDir = session.projectDir?.trim();
  if (projectDir) {
    metadata.push(`- ${labels.projectDir}: ${inlineCode(projectDir)}`);
  }
  const createdAt = toIsoTime(session.createdAt);
  if (createdAt) {
    metadata.push(`- ${labels.createdAt}: ${createdAt}`);
  }
  const lastActive = toIsoTime(session.lastActiveAt);
  if (lastActive) {
    metadata.push(`- ${labels.lastActive}: ${lastActive}`);
  }

  const sections = messages.map((message) => {
    const time = toIsoTime(message.ts);
    const role = labels.roleLabel(message.role);
    const heading = time ? `## ${role} · ${time}` : `## ${role}`;
    return `${heading}\n\n${formatMessageContent(message.content)}`;
  });

  return `${[
    `# ${getSessionExportTitle(session)}`,
    metadata.join("\n"),
    ...sections,
  ].join("\n\n")}\n`;
};

const toFileNameSlug = (value: string | null | undefined) =>
  (value ?? "")
    .replace(/[^\p{L}\p{N}._-]+/gu, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^[-.]+|[-.]+$/g, "");

/** Cuts `value` to at most `maxLength` UTF-16 units without splitting a code point. */
const truncateSlug = (value: string, maxLength: number) => {
  let result = "";
  for (const char of value) {
    if (result.length + char.length > maxLength) break;
    result += char;
  }
  return result.replace(/[-.]+$/, "");
};

/** `session-<provider>-<title or id>-<yyyyMMdd>.md`, at most 80 characters. */
export const buildSessionExportFileName = (
  session: SessionMeta,
  now: Date,
): string => {
  const pad = (n: number) => String(n).padStart(2, "0");
  const date = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}`;
  const provider =
    truncateSlug(
      toFileNameSlug(session.providerId),
      MAX_PROVIDER_SLUG_LENGTH,
    ) || "app";
  const prefix = `session-${provider}-`;
  const suffix = `-${date}.md`;
  const budget = MAX_EXPORT_FILE_NAME_LENGTH - prefix.length - suffix.length;
  const slug =
    truncateSlug(toFileNameSlug(session.title), budget) ||
    truncateSlug(toFileNameSlug(session.sessionId), budget) ||
    "transcript";
  return `${prefix}${slug}${suffix}`;
};
