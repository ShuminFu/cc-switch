import * as React from "react";
import { Button, type ButtonProps } from "@/components/ui/button";

export interface IconButtonProps extends Omit<ButtonProps, "children"> {
  /**
   * A11Y-01: accessible name, required at the type level. Used as both the
   * aria-label and the tooltip (unless `title` is given).
   */
  label: string;
  children: React.ReactNode;
}

/** Icon-only button that always has an accessible name. */
export const IconButton = React.forwardRef<HTMLButtonElement, IconButtonProps>(
  (
    { label, title, size = "icon", type = "button", children, ...props },
    ref,
  ) => (
    <Button
      ref={ref}
      size={size}
      type={type}
      aria-label={label}
      title={title ?? label}
      {...props}
    >
      {children}
    </Button>
  ),
);
IconButton.displayName = "IconButton";
