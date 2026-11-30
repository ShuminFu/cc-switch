import { lazy, Suspense } from "react";
import { Skeleton } from "@/components/ui/skeleton";
import type { MarkdownEditorProps } from "./MarkdownEditorImpl";

// CCS-529: CodeMirror is loaded only when an editor is actually shown.
const MarkdownEditorImpl = lazy(() => import("./MarkdownEditorImpl"));

export type { MarkdownEditorProps };

export default function MarkdownEditor(props: MarkdownEditorProps) {
  return (
    <Suspense
      fallback={
        <Skeleton
          className="w-full"
          style={{ minHeight: props.minHeight ?? "300px" }}
        />
      }
    >
      <MarkdownEditorImpl {...props} />
    </Suspense>
  );
}
