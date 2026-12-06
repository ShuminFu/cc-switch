// Lightweight stand-in for the CodeMirror-based JsonEditor, used via
// `vi.mock("@/components/JsonEditor", () => import("./helpers/jsonEditorMock"))`.
// Editors without an id can be located by their placeholder.
interface JsonEditorMockProps {
  id?: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
}

export default function JsonEditorMock({
  id,
  value,
  onChange,
  placeholder,
}: JsonEditorMockProps) {
  return (
    <textarea
      aria-label={id ?? "json-editor"}
      data-testid="json-editor"
      placeholder={placeholder}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  );
}
