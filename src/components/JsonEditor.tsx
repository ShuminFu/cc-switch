import { lazy, Suspense } from "react";
import { Skeleton } from "@/components/ui/skeleton";
import type { JsonEditorProps } from "./JsonEditorImpl";

// CCS-529: CodeMirror is loaded only when an editor is actually shown.
const JsonEditorImpl = lazy(() => import("./JsonEditorImpl"));

function editorHeight({ height, rows = 12 }: JsonEditorProps) {
  if (typeof height === "number") return `${height}px`;
  return height ?? `${rows * 1.5 + 1}rem`;
}

export type { JsonEditorProps };

export default function JsonEditor(props: JsonEditorProps) {
  return (
    <Suspense
      fallback={
        <Skeleton className="w-full" style={{ height: editorHeight(props) }} />
      }
    >
      <JsonEditorImpl {...props} />
    </Suspense>
  );
}
