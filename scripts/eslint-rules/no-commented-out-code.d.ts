import type { Rule } from "eslint";

declare const rule: Rule.RuleModule & {
  meta: { messages: Record<string, string> };
};
export default rule;

export interface CommentBlock {
  type: string;
  column: number;
  comments: import("estree").Comment[];
  end: number;
}

export function stripMarkers(comment: import("estree").Comment): string;
export function normalizeBlock(text: string): string;
export function blockHash(text: string): string;
export function parsesAsCode(text: string): boolean;
export function commentBlocks(sourceCode: unknown): CommentBlock[];
