import type { ReactNode } from "react";
import { Info } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

/** 同步设置表单的一行：左侧标签（可带小号说明），右侧控件。 */
export function SyncFieldRow({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center gap-4">
      <label className="w-40 text-xs font-medium text-foreground shrink-0">
        {label}
        {hint && (
          <span className="block text-[10px] font-normal text-muted-foreground">
            {hint}
          </span>
        )}
      </label>
      {children}
    </div>
  );
}

/** 文本输入行 */
export function SyncTextField({
  label,
  hint,
  value,
  onChange,
  onBlur,
  placeholder,
  disabled,
  secret = false,
}: {
  label: string;
  hint?: string;
  value: string;
  onChange: (value: string) => void;
  onBlur?: () => void;
  placeholder?: string;
  disabled: boolean;
  /** 密码类字段：type=password 且关闭自动填充 */
  secret?: boolean;
}) {
  return (
    <SyncFieldRow label={label} hint={hint}>
      <Input
        type={secret ? "password" : undefined}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onBlur={onBlur}
        placeholder={placeholder}
        className="text-xs flex-1"
        autoComplete={secret ? "off" : undefined}
        disabled={disabled}
      />
    </SyncFieldRow>
  );
}

/** 开关行（标签顶对齐，开关略下移与标签首行对齐） */
export function SyncSwitchField({
  label,
  hint,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled: boolean;
}) {
  return (
    <div className="flex items-start gap-4">
      <label className="w-40 text-xs font-medium text-foreground shrink-0">
        {label}
        {hint && (
          <span className="block text-[10px] font-normal text-muted-foreground">
            {hint}
          </span>
        )}
      </label>
      <div className="pt-1">
        <Switch
          checked={checked}
          onCheckedChange={onChange}
          aria-label={label}
          disabled={disabled}
        />
      </div>
    </div>
  );
}

/** 服务预设下拉行 */
export function SyncPresetField({
  label,
  value,
  options,
  onChange,
  disabled,
}: {
  label: string;
  value: string;
  options: { id: string; label: string }[];
  onChange: (id: string) => void;
  disabled: boolean;
}) {
  return (
    <SyncFieldRow label={label}>
      <Select value={value} onValueChange={onChange} disabled={disabled}>
        <SelectTrigger className="text-xs flex-1">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map((o) => (
            <SelectItem key={o.id} value={o.id}>
              {o.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </SyncFieldRow>
  );
}

/** 预设说明（与输入框左缘对齐） */
export function SyncPresetHint({ text }: { text: string }) {
  return (
    <div className="flex items-start gap-2 pl-44 text-xs text-muted-foreground">
      <Info className="h-3.5 w-3.5 shrink-0 mt-0.5" />
      <span>{text}</span>
    </div>
  );
}
