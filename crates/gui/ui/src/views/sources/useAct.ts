import { useCallback, useState } from 'react';

import { ApiError } from '../../api';

export interface Act {
  /** Runs `call`; when it fails, `problem` says "Couldn't {what}: {why}". True if it worked. */
  run: (what: string, call: () => Promise<unknown>) => Promise<boolean>;
  problem: string | null;
  fail: (problem: string) => void;
  dismiss: () => void;
}

/** Changes to the daemon, and what went wrong with the last one. */
export function useAct(): Act {
  const [problem, setProblem] = useState<string | null>(null);
  const run = useCallback(async (what: string, call: () => Promise<unknown>) => {
    setProblem(null);
    try {
      await call();
      return true;
    } catch (error) {
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      setProblem(`Couldn't ${what}: ${why}`);
      return false;
    }
  }, []);
  const dismiss = useCallback(() => {
    setProblem(null);
  }, []);
  return { run, problem, fail: setProblem, dismiss };
}
