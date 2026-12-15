import React, { useRef, useEffect, useMemo } from "react";
import { EditorView, basicSetup } from "codemirror";
import { json } from "@codemirror/lang-json";
import { javascript } from "@codemirror/lang-javascript";
import { oneDark } from "@codemirror/theme-one-dark";
import {
  Annotation,
  Compartment,
  EditorState,
  type Extension,
} from "@codemirror/state";
import { placeholder } from "@codemirror/view";
import { linter, Diagnostic } from "@codemirror/lint";
import { useTranslation } from "react-i18next";
import { Wand2 } from "lucide-react";
import { toast } from "sonner";
import { formatJSON } from "@/utils/formatters";
import { useDarkMode } from "@/hooks/useDarkMode";

interface JsonEditorProps {
  /** Forwarded to the editable content element so `<label htmlFor>` works. */
  id?: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  /** Defaults to following the `dark` class on `<html>`. */
  darkMode?: boolean;
  rows?: number;
  showValidation?: boolean;
  language?: "json" | "javascript";
  height?: string | number;
}

// Marks the transaction that copies a new `value` prop into the editor, so
// it is not reported back through onChange as if the user had typed it.
const externalValueSync = Annotation.define<boolean>();

// 边框/选中等样式在 oneDark 之后再声明一次以覆盖其默认值
const borderOverrides = {
  ".cm-editor": {
    border: "1px solid hsl(var(--border))",
    borderRadius: "0.5rem",
    background: "transparent",
  },
  ".cm-editor.cm-focused": {
    outline: "none",
    borderColor: "hsl(var(--primary))",
  },
  ".cm-scroller": {
    background: "transparent",
  },
  ".cm-gutters": {
    background: "transparent",
    borderRight: "1px solid hsl(var(--border))",
    color: "hsl(var(--muted-foreground))",
  },
  ".cm-selectionBackground, .cm-content ::selection": {
    background: "hsl(var(--primary) / 0.18)",
  },
  ".cm-selectionMatch": {
    background: "hsl(var(--primary) / 0.12)",
  },
  ".cm-activeLine": {
    background: "hsl(var(--primary) / 0.08)",
  },
  ".cm-activeLineGutter": {
    background: "hsl(var(--primary) / 0.08)",
  },
};

// 使用 baseTheme 定义基础样式，优先级低于 oneDark，但可以正确响应主题
const baseTheme = EditorView.baseTheme(borderOverrides);

const darkThemeExtension: Extension = [
  oneDark,
  EditorView.theme(borderOverrides),
];

function sizingExtension(rows: number, height?: string | number): Extension {
  const minHeightPx = height ? undefined : Math.max(1, rows) * 18;
  const heightValue = height
    ? typeof height === "number"
      ? `${height}px`
      : height
    : undefined;
  return EditorView.theme({
    "&": heightValue
      ? { height: heightValue }
      : { minHeight: `${minHeightPx}px` },
    ".cm-scroller": { overflow: "auto" },
    ".cm-content": {
      fontFamily:
        "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace",
      fontSize: "14px",
    },
  });
}

const JsonEditor: React.FC<JsonEditorProps> = ({
  id,
  value,
  onChange,
  placeholder: placeholderText = "",
  darkMode: darkModeProp,
  rows = 12,
  showValidation = true,
  language = "json",
  height,
}) => {
  const { t } = useTranslation();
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
    language: new Compartment(),
    linter: new Compartment(),
    placeholder: new Compartment(),
    sizing: new Compartment(),
    attributes: new Compartment(),
  }).current;

  // JSON linter 函数
  const jsonLinter = useMemo(
    () =>
      linter((view) => {
        const diagnostics: Diagnostic[] = [];
        if (!showValidation || language !== "json") return diagnostics;

        const doc = view.state.doc.toString();
        if (!doc.trim()) return diagnostics;

        try {
          const parsed = JSON.parse(doc);
          // 检查是否是JSON对象
          if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
            // 格式正确
          } else {
            diagnostics.push({
              from: 0,
              to: doc.length,
              severity: "error",
              message: t("jsonEditor.mustBeObject"),
            });
          }
        } catch (e) {
          // 简单处理JSON解析错误
          const message =
            e instanceof SyntaxError ? e.message : t("jsonEditor.invalidJson");
          diagnostics.push({
            from: 0,
            to: doc.length,
            severity: "error",
            message,
          });
        }

        return diagnostics;
      }),
    [showValidation, language, t],
  );

  const languageExtension = () =>
    language === "javascript" ? javascript() : json();
  const attributesExtension = () =>
    EditorView.contentAttributes.of(id ? { id } : {});

  // 每次挂载只创建一次 EditorView；其余变化通过 compartment.reconfigure 应用
  useEffect(() => {
    if (!editorRef.current) return;

    const state = EditorState.create({
      doc: value,
      extensions: [
        basicSetup,
        compartments.language.of(languageExtension()),
        compartments.placeholder.of(placeholder(placeholderText || "")),
        baseTheme,
        compartments.sizing.of(sizingExtension(rows, height)),
        compartments.linter.of(jsonLinter),
        compartments.theme.of(darkMode ? darkThemeExtension : []),
        compartments.attributes.of(attributesExtension()),
        EditorView.updateListener.of((update) => {
          const editedByUser = update.transactions.some(
            (tr) => tr.docChanged && !tr.annotation(externalValueSync),
          );
          if (editedByUser) {
            onChangeRef.current(update.state.doc.toString());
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
    reconfigure(compartments.theme, darkMode ? darkThemeExtension : []);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [darkMode]);

  useEffect(() => {
    reconfigure(compartments.language, languageExtension());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [language]);

  useEffect(() => {
    reconfigure(compartments.linter, jsonLinter);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jsonLinter]);

  useEffect(() => {
    reconfigure(compartments.placeholder, placeholder(placeholderText || ""));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [placeholderText]);

  useEffect(() => {
    reconfigure(compartments.sizing, sizingExtension(rows, height));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, height]);

  useEffect(() => {
    reconfigure(compartments.attributes, attributesExtension());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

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

  // 格式化处理函数
  const handleFormat = () => {
    if (!viewRef.current) return;

    const currentValue = viewRef.current.state.doc.toString();
    if (!currentValue.trim()) return;

    try {
      const formatted = formatJSON(currentValue);
      onChangeRef.current(formatted);
      toast.success(t("common.formatSuccess", { defaultValue: "格式化成功" }), {
        closeButton: true,
      });
    } catch (error) {
      const errorMessage =
        error instanceof Error ? error.message : String(error);
      toast.error(
        t("common.formatError", {
          defaultValue: "格式化失败：{{error}}",
          error: errorMessage,
        }),
      );
    }
  };

  const isFullHeight = height === "100%";

  return (
    <div
      style={{ width: "100%", height: isFullHeight ? "100%" : "auto" }}
      className={isFullHeight ? "flex flex-col" : ""}
    >
      <div
        ref={editorRef}
        style={{ width: "100%", height: isFullHeight ? undefined : "auto" }}
        className={isFullHeight ? "flex-1 min-h-0" : ""}
      />
      {language === "json" && (
        <button
          type="button"
          onClick={handleFormat}
          className={`${isFullHeight ? "mt-2 flex-shrink-0" : "mt-2"} inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-gray-700 dark:text-gray-300 hover:text-blue-600 dark:hover:text-blue-400 transition-colors`}
        >
          <Wand2 className="w-3.5 h-3.5" />
          {t("common.format", { defaultValue: "格式化" })}
        </button>
      )}
    </div>
  );
};

export default JsonEditor;
