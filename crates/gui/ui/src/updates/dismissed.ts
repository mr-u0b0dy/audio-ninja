/** The version whose notice was put away on this device. A newer one shows again. */
export const DISMISSED_STORAGE_KEY = 'audio-ninja.update-dismissed';

export function loadDismissed(storage: Pick<Storage, 'getItem'> | undefined): string | null {
  try {
    return storage?.getItem(DISMISSED_STORAGE_KEY) ?? null;
  } catch {
    return null;
  }
}

export function saveDismissed(
  storage: Pick<Storage, 'setItem'> | undefined,
  version: string,
): void {
  try {
    storage?.setItem(DISMISSED_STORAGE_KEY, version);
  } catch {
    // Kept nowhere: the notice comes back when the app is opened again.
  }
}
