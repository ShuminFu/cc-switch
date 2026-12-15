import React, { useRef, useEffect } from "react";
import { EditorView, basicSetup } from "codemirror";
import { markdown } from "@codemirror/lang-markdown";
import { oneDark } from "@codemirror/theme-one-dark";
import {
  Annotation,
  Compartment,
  EditorState,
  type Extension,
} from "@codemirror/state";
import { placeholder as placeholderExt } from "@codemirror/view";
import { useDarkMode } from "@/hooks/useDarkMode";

interface MarkdownEditorProps {
  value: string;
  onChange?: (value: string) => void;
  placeholder?: string;
  /** Defaults to following the `dark` class on `<html>`. */
  darkMode?: boolean;
  readOnly?: boolean;
  className?: string;
  minHeight?: string;
  maxHeight?: string;
}

// 基础主题（尺寸相关样式放在 sizing compartment 中）
const baseTheme = EditorView.baseTheme({
  ".cm-scroller": {
    overflow: "auto",
    fontFamily:
      "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace",
    fontSize: "14px",
  },
  "&light .cm-content, &dark .cm-content": {
    padding: "12px 0",
  },
  "&light .cm-editor, &dark .cm-editor": {
    backgroundColor: "transparent",
  },
  "&.cm-focused": {
    outline: "none",
  },
});

// 浅色模式下的简单样式调整，使其更融入 UI
const lightTheme = EditorView.theme(
  {
    "&": {
      backgroundColor: "transparent",
    },
    ".cm-content": {
      color: "#374151", // text-gray-700
    },
    ".cm-gutters": {
      backgroundColor: "#f9fafb", // bg-gray-50
      color: "#9ca3af", // text-gray-400
      borderRight: "1px solid #e5e7eb", // border-gray-200
    },
    ".cm-activeLineGutter": {
      backgroundColor: "#e5e7eb",
    },
  },
  { dark: false },
);

// Marks the transaction that copies a new `value` prop into the editor, so
// it is not reported back through onChange as if the user had typed it.
const externalValueSync = Annotation.define<boolean>();

// 只读模式：禁止编辑并隐藏光标和高亮行
const readOnlyExtension = (readOnly: boolean): Extension =>
  readOnly
    ? [
        EditorState.readOnly.of(true),
        EditorView.theme({
          ".cm-cursor, .cm-dropCursor": { border: "none" },
          ".cm-activeLine": { backgroundColor: "transparent !important" },
          ".cm-activeLineGutter": { backgroundColor: "transparent !important" },
        }),
      ]
    : [];

const MarkdownEditor: React.FC<MarkdownEditorProps> = ({
  value,
  onChange,
  placeholder: placeholderText = "",
  darkMode: darkModeProp,
  readOnly = false,
  className = "",
  minHeight = "300px",
  maxHeight,
}) => {
  const systemDarkMode = useDarkMode();
  const darkMode = darkModeProp ?? systemDarkMode;
  const editorRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  // 监听器总是调用最新的 onChange，避免闭包读到首次渲染时的状态
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  // 可在不重建 EditorView 的情况下重新配置的部分（保留撤销历史与选区）
  const compartments = useRef({
    theme: new Compartment(),
    readOnly: new Compartment(),
    placeholder: new Compartment(),
    sizing: new Compartment(),
  }).current;

  const sizingExtension = (): Extension =>
    EditorView.theme({
      "&": {
        height: "100%",
        minHeight,
        maxHeight: maxHeight || "none",
      },
    });

  const placeholderExtension = (): Extension =>
    readOnly ? [] : placeholderExt(placeholderText);

  // 每次挂载只创建一次 EditorView；其余变化通过 compartment.reconfigure 应用
  useEffect(() => {
    if (!editorRef.current) return;

    const state = EditorState.create({
      doc: value,
      extensions: [
        basicSetup,
        markdown(),
        baseTheme,
        compartments.sizing.of(sizingExtension()),
        EditorView.lineWrapping,
        compartments.readOnly.of(readOnlyExtension(readOnly)),
        compartments.placeholder.of(placeholderExtension()),
        compartments.theme.of(darkMode ? oneDark : lightTheme),
        EditorView.updateListener.of((update) => {
          const editedByUser = update.transactions.some(
            (tr) => tr.docChanged && !tr.annotation(externalValueSync),
          );
          if (editedByUser && !update.state.readOnly) {
            onChangeRef.current?.(update.state.doc.toString());
          }
        }),
      ],
    });

    const view = new EditorView({
      state,
      parent: editorRef.current,
    });

    viewRef.current = view;

    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- built once per mount; updates go through compartments below
  }, []);

  const reconfigure = (compartment: Compartment, extension: Extension) => {
    viewRef.current?.dispatch({
      effects: compartment.reconfigure(extension),
    });
  };

  useEffect(() => {
    reconfigure(compartments.theme, darkMode ? oneDark : lightTheme);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [darkMode]);

  useEffect(() => {
    reconfigure(compartments.readOnly, readOnlyExtension(readOnly));
    reconfigure(compartments.placeholder, placeholderExtension());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [readOnly, placeholderText]);

  useEffect(() => {
    reconfigure(compartments.sizing, sizingExtension());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [minHeight, maxHeight]);

  // 当 value 从外部改变时更新编辑器内容
  useEffect(() => {
    if (viewRef.current && viewRef.current.state.doc.toString() !== value) {
      const transaction = viewRef.current.state.update({
        changes: {
          from: 0,
          to: viewRef.current.state.doc.length,
          insert: value,
        },
        annotations: externalValueSync.of(true),
      });
      viewRef.current.dispatch(transaction);
    }
  }, [value]);

  return (
    <div
      ref={editorRef}
      className={`border rounded-md overflow-hidden ${
        darkMode ? "border-gray-800" : "border-gray-200"
      } ${className}`}
    />
  );
};

export default MarkdownEditor;
