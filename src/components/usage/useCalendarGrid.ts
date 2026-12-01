import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";

const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;

const addDays = (d: Date, n: number) =>
  new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);

/** Same day-of-month `n` months later, clamped to the month's last day. */
const addMonths = (d: Date, n: number) => {
  const target = new Date(d.getFullYear(), d.getMonth() + n, 1);
  const last = new Date(
    target.getFullYear(),
    target.getMonth() + 1,
    0,
  ).getDate();
  return new Date(
    target.getFullYear(),
    target.getMonth(),
    Math.min(d.getDate(), last),
  );
};

/**
 * A11Y-04: keyboard model of the WAI-ARIA date grid.
 *
 * One day is the tab stop (roving tabindex). Arrows move by a day / week,
 * Home / End to the start / end of the week, PageUp / PageDown by a month
 * (with Shift: a year). Moving into another month shows that month.
 */
export function useCalendarGrid({
  displayMonth,
  setDisplayMonth,
  calendarDays,
}: {
  displayMonth: Date;
  setDisplayMonth: (month: Date) => void;
  calendarDays: Date[];
}) {
  const [focusDay, setFocusDay] = useState<Date>(() => displayMonth);
  const refs = useRef(new Map<string, HTMLButtonElement>());
  const pendingFocus = useRef(false);

  useEffect(() => {
    if (!pendingFocus.current) return;
    const el = refs.current.get(dayKey(focusDay));
    if (el) {
      el.focus();
      pendingFocus.current = false;
    }
  }, [focusDay, displayMonth, calendarDays]);

  const visible = calendarDays.some((d) => dayKey(d) === dayKey(focusDay));
  const tabStopKey = visible
    ? dayKey(focusDay)
    : dayKey(new Date(displayMonth.getFullYear(), displayMonth.getMonth(), 1));

  const moveTo = useCallback(
    (day: Date) => {
      setFocusDay(day);
      if (
        day.getMonth() !== displayMonth.getMonth() ||
        day.getFullYear() !== displayMonth.getFullYear()
      ) {
        setDisplayMonth(new Date(day.getFullYear(), day.getMonth(), 1));
      }
      pendingFocus.current = true;
    },
    [displayMonth, setDisplayMonth],
  );

  const onKeyDown = useCallback(
    (event: KeyboardEvent<HTMLElement>, day: Date) => {
      let next: Date | null = null;
      switch (event.key) {
        case "ArrowRight":
          next = addDays(day, 1);
          break;
        case "ArrowLeft":
          next = addDays(day, -1);
          break;
        case "ArrowDown":
          next = addDays(day, 7);
          break;
        case "ArrowUp":
          next = addDays(day, -7);
          break;
        case "Home":
          next = addDays(day, -day.getDay());
          break;
        case "End":
          next = addDays(day, 6 - day.getDay());
          break;
        case "PageUp":
          next = addMonths(day, event.shiftKey ? -12 : -1);
          break;
        case "PageDown":
          next = addMonths(day, event.shiftKey ? 12 : 1);
          break;
        default:
          return;
      }
      event.preventDefault();
      moveTo(next);
    },
    [moveTo],
  );

  const registerRef = useCallback(
    (day: Date) => (el: HTMLButtonElement | null) => {
      const key = dayKey(day);
      if (el) refs.current.set(key, el);
      else refs.current.delete(key);
    },
    [],
  );

  return {
    isTabStop: (day: Date) => dayKey(day) === tabStopKey,
    onKeyDown,
    registerRef,
    /** Focus target when the grid (re)opens, without moving DOM focus. */
    setFocusDay,
    onDayFocus: setFocusDay,
  };
}
