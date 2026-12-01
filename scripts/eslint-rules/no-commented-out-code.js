// CCS-1422: "no commented-out code", without a third-party plugin.
//
// Consecutive `//` comments form one block; a `/* */` comment (including a
// JSX `{/* */}` comment) is one block. A block is reported when its text,
// with comment markers removed, parses as TypeScript/JSX and is more than a
// lone word or value, i.e. it reads as code rather than prose.
//
// Options: { exceptions: [{ file, blocks, reason }] } — a block whose
// normalized text (trimmed lines joined with "\n") hashes to one of the
// SHA-256 values in `blocks`, in a file ending with `file`, is allowed. The
// hashes name existing blocks, so editing them or adding commented-out code
// elsewhere in that file is still reported.
import crypto from "node:crypto";
import tseslint from "typescript-eslint";

const DIRECTIVE =
  /^\s*(eslint|global\s|globals\s|exported\s|@ts-|prettier-ignore|istanbul\s|c8\s|v8\s|#region|#endregion|<reference)/;
// Characters prose rarely needs but code does.
const CODE_HINT =
  /[;{}()=<>[\]]|=>|\b(import|export|const|let|return|if|await)\b/;

export function stripMarkers(comment) {
  if (comment.type === "Line") return comment.value;
  return comment.value
    .split("\n")
    .map((line) => line.replace(/^\s*\*(?!\/)/, ""))
    .join("\n");
}

/** Trimmed, non-empty lines joined with "\n": the text exceptions hash. */
export function normalizeBlock(text) {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .join("\n");
}

export function blockHash(text) {
  return crypto.createHash("sha256").update(normalizeBlock(text)).digest("hex");
}

const TRIVIAL = new Set([
  "Identifier",
  "Literal",
  "TemplateLiteral",
  "ThisExpression",
  "MemberExpression",
]);

const PARSE_OPTIONS = {
  ecmaVersion: "latest",
  sourceType: "module",
  ecmaFeatures: { jsx: true },
  range: true,
};

function parse(source) {
  try {
    return tseslint.parser.parseForESLint(source, PARSE_OPTIONS).ast;
  } catch {
    return null;
  }
}

/** Parses as code on its own or as JSX children (`<div>…</div>` siblings). */
function codeRun(source) {
  const ast = parse(source);
  if (ast) return isCode(ast, source);
  if (source.startsWith("<")) {
    const wrapped = `<>${source}</>`;
    const wrappedAst = parse(wrapped);
    return Boolean(wrappedAst && isCode(wrappedAst, wrapped));
  }
  return false;
}

// A line that can start code (as opposed to prose).
const CODE_START =
  /^(<[A-Za-z>]|[{}]|(import|export|const|let|var|function|return|if|for|while|await|async|type|interface)\b|[A-Za-z_$][\w$.]*\s*(\(|=[^=]|\+\+|--))/;
const MAX_LINES = 80;

export function parsesAsCode(text) {
  const source = normalizeBlock(text);
  if (!source || !CODE_HINT.test(source)) return false;
  // A single sentence is prose, even with a call in it.
  if (/^[^\n]*\.$/.test(source) && !/[;{}]/.test(source)) return false;
  if (codeRun(source)) return true;
  // Prose around code ("Restore with: … <div>…</div>"): look for a run of
  // at least two lines that parses as code.
  const lines = source.split("\n").slice(0, MAX_LINES);
  for (let start = 0; start < lines.length - 1; start++) {
    if (!CODE_START.test(lines[start])) continue;
    for (let end = lines.length; end > start + 1; end--) {
      if (codeRun(lines.slice(start, end).join("\n"))) return true;
    }
  }
  return false;
}

function isCode(ast, source) {
  return ast.body.some((node) => isCodeStatement(node, source));
}

function isCodeStatement(node, source) {
  if (node.type === "ExpressionStatement") {
    const expr = node.expression;
    if (TRIVIAL.has(expr.type)) return false;
    // "a, b" or "word - word" is prose more often than code.
    if (expr.type === "SequenceExpression") return false;
    if (expr.type === "BinaryExpression" && /^[-+*/]$/.test(expr.operator)) {
      return false;
    }
    // "Title (note)": a space before the parenthesis reads as prose.
    if (
      expr.type === "CallExpression" &&
      /^\s/.test(source.slice(expr.callee.range[1], expr.range[1]))
    ) {
      return false;
    }
    return true;
  }
  // "Note: …" parses as a label; "{ env: { KEY } }" describes a shape.
  if (node.type === "LabeledStatement") return false;
  if (node.type === "BlockStatement") {
    return node.body.some((child) => isCodeStatement(child, source));
  }
  return true;
}

/** Groups adjacent line comments (nothing but whitespace between them). */
export function commentBlocks(sourceCode) {
  const blocks = [];
  let current = null;
  for (const comment of sourceCode.getAllComments()) {
    if (comment.type === "Shebang") continue;
    if (DIRECTIVE.test(comment.value)) {
      current = null;
      continue;
    }
    const between =
      current && sourceCode.text.slice(current.end, comment.range[0]);
    if (
      current &&
      comment.type === "Line" &&
      current.type === "Line" &&
      /^\s*$/.test(between) &&
      between.split("\n").length === 2 &&
      comment.loc.start.column === current.column
    ) {
      current.comments.push(comment);
      current.end = comment.range[1];
      continue;
    }
    current = {
      type: comment.type,
      column: comment.loc.start.column,
      comments: [comment],
      end: comment.range[1],
    };
    blocks.push(current);
  }
  return blocks;
}

export default {
  meta: {
    type: "suggestion",
    docs: { description: "Disallow commented-out code (CCS-1422)." },
    schema: [
      {
        type: "object",
        properties: {
          exceptions: {
            type: "array",
            items: {
              type: "object",
              properties: {
                file: { type: "string" },
                blocks: { type: "array", items: { type: "string" } },
                reason: { type: "string" },
              },
              required: ["file", "blocks", "reason"],
              additionalProperties: false,
            },
          },
        },
        additionalProperties: false,
      },
    ],
    messages: {
      commentedOut:
        "Remove commented-out code; version control keeps the old version (CCS-1422).",
    },
  },
  create(context) {
    const filename = context.filename.split("\\").join("/");
    const exceptions = (context.options[0]?.exceptions ?? []).filter((e) =>
      filename.endsWith(e.file),
    );
    return {
      Program() {
        const sourceCode = context.sourceCode;
        for (const block of commentBlocks(sourceCode)) {
          const text = block.comments.map(stripMarkers).join("\n");
          if (!parsesAsCode(text)) continue;
          const hash = blockHash(text);
          if (exceptions.some((e) => e.blocks.includes(hash))) continue;
          context.report({
            loc: {
              start: block.comments[0].loc.start,
              end: block.comments[block.comments.length - 1].loc.end,
            },
            messageId: "commentedOut",
          });
        }
      },
    };
  },
};
