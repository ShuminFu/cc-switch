/**
 * Drop-in replacement for `@/components/ui/select` (Radix) that renders a
 * native <select>, which jsdom can drive with `userEvent.selectOptions`.
 *
 *   vi.mock("@/components/ui/select", () => import("../utils/nativeSelectMock"));
 */
import type { ReactNode } from "react";

export const Select = ({
  value,
  onValueChange,
  disabled,
  children,
}: {
  value?: string;
  onValueChange?: (value: string) => void;
  disabled?: boolean;
  children?: ReactNode;
}) => (
  <select
    value={value ?? ""}
    disabled={disabled}
    onChange={(event) => onValueChange?.(event.target.value)}
  >
    <option value="" disabled>
      --
    </option>
    {children}
  </select>
);

export const SelectTrigger = ({ children }: { children?: ReactNode }) => (
  <>{children}</>
);
export const SelectValue = () => null;
export const SelectContent = ({ children }: { children?: ReactNode }) => (
  <>{children}</>
);
export const SelectGroup = ({ children }: { children?: ReactNode }) => (
  <>{children}</>
);
export const SelectLabel = () => null;
export const SelectSeparator = () => null;
export const SelectItem = ({
  value,
  children,
}: {
  value: string;
  children?: ReactNode;
}) => <option value={value}>{children}</option>;
