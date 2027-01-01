/** The outputs whose last warning was put away on this device. They warn again once charged. */
export const TOLD_STORAGE_KEY = 'audio-ninja.battery-told';

export function loadTold(storage: Pick<Storage, 'getItem'> | undefined): string[] {
  try {
    const told: unknown = JSON.parse(storage?.getItem(TOLD_STORAGE_KEY) ?? '[]');
    return Array.isArray(told) ? told.filter((id) => typeof id === 'string') : [];
  } catch {
    return [];
  }
}

export function saveTold(storage: Pick<Storage, 'setItem'> | undefined, told: string[]): void {
  try {
    storage?.setItem(TOLD_STORAGE_KEY, JSON.stringify(told));
  } catch {
    // Kept nowhere: the warning comes back when the app is opened again.
  }
}
