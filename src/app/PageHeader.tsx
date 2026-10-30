import {
  createContext,
  useContext,
  type CSSProperties,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

/**
 * Header slots owned by the shell and filled by pages (FE-ARCH-02).
 *
 * The shell renders the header chrome and two empty containers; a page
 * declares its own header content with `<PageHeaderStart>` (left, used by the
 * root page in place of the back button + title) and `<PageHeaderActions>`
 * (right). This replaces the shell calling into pages through `useRef<any>`
 * imperative handles.
 */
export interface PageHeaderSlots {
  start: HTMLElement | null;
  actions: HTMLElement | null;
}

const PageHeaderContext = createContext<PageHeaderSlots>({
  start: null,
  actions: null,
});

export const PageHeaderSlotsProvider = PageHeaderContext.Provider;

/** `-webkit-app-region` is not in React's CSSProperties. */
export const NO_DRAG_STYLE = { WebkitAppRegion: "no-drag" } as CSSProperties;

export function PageHeaderStart({ children }: { children: ReactNode }) {
  const { start } = useContext(PageHeaderContext);
  return start ? createPortal(children, start) : null;
}

export function PageHeaderActions({ children }: { children: ReactNode }) {
  const { actions } = useContext(PageHeaderContext);
  return actions ? createPortal(children, actions) : null;
}

/**
 * The right side of the header (upstream layout, f5f4281d0 / 0cb6e0141): a
 * flexible middle slot that may shrink (the app switcher collapses its own
 * overflow into a "more" menu), and a fixed right end whose primary actions
 * (add provider, etc.) are never pushed out.
 */
export function HeaderToolbar({
  children,
  middle,
}: {
  children: ReactNode;
  /** Shrinkable content before the fixed actions (e.g. the app switcher). */
  middle?: ReactNode;
}) {
  return (
    <>
      <div className="flex flex-1 min-w-0 items-center justify-end overflow-hidden py-4">
        {middle}
      </div>
      <div className="flex shrink-0 items-center py-4">
        <div
          className="flex shrink-0 items-center gap-1.5"
          style={NO_DRAG_STYLE}
        >
          {children}
        </div>
      </div>
    </>
  );
}
