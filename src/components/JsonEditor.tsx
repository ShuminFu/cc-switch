import React, { Suspense, lazy, memo } from "react";
import type { JsonEditorProps } from "./JsonEditorImpl";

export type { JsonEditorProps };

// PERF-01: CodeMirror is only downloaded when an editor is first rendered.
const JsonEditorImpl = lazy(() => import("./JsonEditorImpl"));

const JsonEditor: React.FC<JsonEditorProps> = (props) => {
  const { height, rows = 12 } = props;
  const fallbackHeight =
    height === undefined
      ? `${Math.max(1, rows) * 18}px`
      : typeof height === "number"
        ? `${height}px`
        : height;
  return (
    <Suspense
      fallback={
        <div
          aria-busy="true"
          className="w-full rounded-md border border-border bg-muted/30"
          style={{ height: fallbackHeight }}
        />
      }
    >
      <JsonEditorImpl {...props} />
    </Suspense>
  );
};

// Memoized: a parent re-render (e.g. a keystroke in a sibling field) does not
// reach CodeMirror unless the editor's own props changed.
export default memo(JsonEditor);
