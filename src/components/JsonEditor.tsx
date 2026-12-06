import React, { Suspense, lazy } from "react";
import type { JsonEditorProps } from "./JsonEditorImpl";

// CodeMirror is only pulled in when an editor is actually rendered.
const JsonEditorImpl = lazy(() => import("./JsonEditorImpl"));

const JsonEditor: React.FC<JsonEditorProps> = (props) => {
  const { height, rows = 12 } = props;

  return (
    <Suspense
      fallback={
        <div
          className="w-full rounded-lg border"
          style={height ? { height } : { minHeight: Math.max(1, rows) * 18 }}
        />
      }
    >
      <JsonEditorImpl {...props} />
    </Suspense>
  );
};

export type { JsonEditorProps };
export default JsonEditor;
