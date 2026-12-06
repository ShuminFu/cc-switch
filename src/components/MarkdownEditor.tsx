import React, { Suspense, lazy } from "react";
import type { MarkdownEditorProps } from "./MarkdownEditorImpl";

// CodeMirror is only pulled in when an editor is actually rendered.
const MarkdownEditorImpl = lazy(() => import("./MarkdownEditorImpl"));

const MarkdownEditor: React.FC<MarkdownEditorProps> = (props) => {
  const {
    darkMode = false,
    className = "",
    minHeight = "300px",
    maxHeight,
  } = props;

  return (
    <Suspense
      fallback={
        <div
          className={`border rounded-md ${
            darkMode ? "border-gray-800" : "border-gray-200"
          } ${className}`}
          style={{ minHeight, maxHeight }}
        />
      }
    >
      <MarkdownEditorImpl {...props} />
    </Suspense>
  );
};

export type { MarkdownEditorProps };
export default MarkdownEditor;
