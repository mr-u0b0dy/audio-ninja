/** What this device remembers of the first setup, so that it opens by itself only when it helps. */
export const FIRST_RUN_STORAGE_KEY = 'audio-ninja.first-run';

export interface Seen {
  /** A daemon has answered this device before. */
  connected: boolean;
  /** The daemons, by address, whose setup was skipped. */
  skipped: readonly string[];
}

export function loadSeen(storage: Pick<Storage, 'getItem'> | undefined): Seen {
  try {
    const stored: unknown = JSON.parse(storage?.getItem(FIRST_RUN_STORAGE_KEY) ?? '{}');
    if (stored && typeof stored === 'object') {
      const { connected, skipped } = stored as Record<string, unknown>;
      return {
        connected: connected === true,
        skipped: Array.isArray(skipped)
          ? skipped.filter((a): a is string => typeof a === 'string')
          : [],
      };
    }
  } catch {
    // Blocked storage or a damaged entry.
  }
  return { connected: false, skipped: [] };
}

export function saveSeen(
  storage: Pick<Storage, 'getItem' | 'setItem'> | undefined,
  change: { connected?: true; skip?: string },
): void {
  const { connected, skipped } = loadSeen(storage);
  if (change.connected && connected && !change.skip) return;
  const next: Seen = {
    connected: connected || change.connected === true,
    skipped: change.skip && !skipped.includes(change.skip) ? [...skipped, change.skip] : skipped,
  };
  try {
    storage?.setItem(FIRST_RUN_STORAGE_KEY, JSON.stringify(next));
  } catch {
    // Kept nowhere: the setup may offer itself again.
  }
}
