import { useEffect, useState } from 'react';

interface KeyedResult<T> {
  key: string;
  data: T | null;
}

/**
 * Fetch data for the current `key` (null = idle) and expose its loading state.
 *
 * - `loading` is true from the moment a key is set or changes until the
 *   response (or error) for that exact key arrives, so it can never get stuck
 *   or be cleared by a stale response.
 * - `data` keeps the last result while a new key loads and is cleared when the
 *   key goes back to null. Errors resolve to `null` data.
 *
 * `fetcher` should be memoised; it is re-run whenever it or `key` changes.
 */
export function useKeyedFetch<T>(key: string | null, fetcher: () => Promise<T>) {
  const [result, setResult] = useState<KeyedResult<T> | null>(null);

  // Clear the previous result when going idle (adjusting state during render)
  if (key === null && result !== null) {
    setResult(null);
  }

  useEffect(() => {
    if (key === null) return;
    let cancelled = false;
    fetcher()
      .then((data) => {
        if (!cancelled) setResult({ key, data });
      })
      .catch(() => {
        if (!cancelled) setResult({ key, data: null });
      });
    return () => {
      cancelled = true;
    };
  }, [key, fetcher]);

  return {
    data: result?.data ?? null,
    loading: key !== null && result?.key !== key,
  };
}
