import * as React from "react";
import { openLink } from "@/lib/openLink";

export type BrowserLinkProps = Omit<
  React.AnchorHTMLAttributes<HTMLAnchorElement>,
  "href" | "target"
> & { href: string };

/**
 * A link that opens in the system browser through `openLink`, so a failure
 * shows a toast. A plain `<a target="_blank">` is handled by the opener
 * plugin's own click handler, whose rejection the app cannot catch.
 */
export const BrowserLink = React.forwardRef<
  HTMLAnchorElement,
  BrowserLinkProps
>(({ href, onClick, rel = "noopener noreferrer", children, ...props }, ref) => (
  <a
    ref={ref}
    href={href}
    rel={rel}
    onClick={(event) => {
      onClick?.(event);
      if (event.defaultPrevented) return;
      event.preventDefault();
      void openLink(href);
    }}
    {...props}
  >
    {children}
  </a>
));
BrowserLink.displayName = "BrowserLink";
