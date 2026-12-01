import { useEffect, useRef } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  typedListen,
  type EventName,
  type EventPayload,
} from "@/lib/safeListen";

/**
 * Subscribes to a Tauri event for the component's lifetime; the payload is
 * typed from the generated event map (CCS-1206). A failed subscription is
 * logged by typedListen and never becomes an unhandled rejection
 * (CCS-1030); the handler may change between renders without resubscribing.
 */
export function useTauriEvent<E extends EventName>(
  eventName: E,
  handler: (payload: EventPayload<E>) => void | Promise<void>,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;

    void typedListen(eventName, (event) => {
      void Promise.resolve()
        .then(() => handlerRef.current(event.payload))
        .catch((error: unknown) =>
          console.error(`Handler for ${eventName} failed`, error),
        );
    }).then((off) => {
      if (disposed) off?.();
      else unlisten = off;
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [eventName]);
}
