import { useCallback, useLayoutEffect, useRef } from "react";

/**
 * A callback whose identity never changes and that always runs the latest render's version.
 * Lets a memoized child (the link field, the playlist) skip renders caused by its parent.
 */
export function useStable<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: A) => ref.current(...args), []);
}
