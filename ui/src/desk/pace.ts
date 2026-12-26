import { useEffect, useRef, useState } from "react";

/** Follows `value`, but changes at most once per `ms`. The last value always arrives. */
export function usePaced<T>(value: T, ms: number): T {
  const [shown, setShown] = useState(value);
  const last = useRef(0);
  useEffect(() => {
    const wait = Math.max(0, last.current + ms - performance.now());
    const set = () => {
      last.current = performance.now();
      setShown(value);
    };
    if (wait === 0) return set();
    const timer = window.setTimeout(set, wait);
    return () => window.clearTimeout(timer);
  }, [value, ms]);
  return shown;
}

/** Asks a query again when the session clock moves, at most once per `ms`. */
export function useFollowClock(refetch: () => void, clock: number | undefined, ms: number): void {
  const paced = usePaced(clock, ms);
  const latest = useRef(refetch);
  latest.current = refetch;
  const seen = useRef(paced);
  useEffect(() => {
    if (seen.current !== paced && seen.current !== undefined) latest.current();
    seen.current = paced;
  }, [paced]);
}
