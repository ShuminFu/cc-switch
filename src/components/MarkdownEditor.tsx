import React, { Suspense, lazy } from "react";
import type { MarkdownEditorProps } from "./MarkdownEditorImpl";

export type { MarkdownEditorProps };

// PERF-01: CodeMirror is only downloaded when an editor is first rendered.
const MarkdownEditorImpl = lazy(() => import("./MarkdownEditorImpl"));

const MarkdownEditor: React.FC<MarkdownEditorProps> = (props) => (
  <Suspense
    fallback={
      <div
        aria-busy="true"
        className={`w-full rounded-md border border-border bg-muted/30 ${props.className ?? ""}`}
        style={{ minHeight: props.minHeight ?? "300px" }}
      />
    }
  >
    <MarkdownEditorImpl {...props} />
  </Suspense>
);

export default MarkdownEditor;
