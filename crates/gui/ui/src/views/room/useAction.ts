import { useCallback, useState } from 'react';

import { ApiError } from '../../api';

export interface Action {
  busy: boolean;
  /** Why the last one didn't work, until the next one or `dismiss`. */
  problem: string | null;
  /** Runs `call`; a failure becomes "Couldn't {what}: {why}". Answers whether it worked. */
  run: (what: string, call: () => Promise<unknown>) => Promise<boolean>;
  fail: (problem: string) => void;
  dismiss: () => void;
}

/** One change to the daemon at a time, and what went wrong with it. */
export function useAction(): Action {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const run = useCallback(async (what: string, call: () => Promise<unknown>) => {
    setProblem(null);
    setBusy(true);
    try {
      await call();
      return true;
    } catch (error) {
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      setProblem(`Couldn't ${what}: ${why}`);
      return false;
    } finally {
      setBusy(false);
    }
  }, []);

  const dismiss = useCallback(() => {
    setProblem(null);
  }, []);
  return { busy, problem, run, fail: setProblem, dismiss };
}
