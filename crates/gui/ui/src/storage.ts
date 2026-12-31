import { phoneApp } from './phone';

/** `localStorage`, or undefined where the browser blocks even looking at it. */
export function browserStorage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

/** Where the daemons and their codes are kept: in the Android app, encrypted. */
export function daemonStorage(): Pick<Storage, 'getItem' | 'setItem'> | undefined {
  const phone = phoneApp();
  if (!phone) return browserStorage();
  return {
    getItem: (key) => phone.recall(key) || bringOver(key),
    setItem: (key, text) => {
      phone.keep(key, text);
    },
  };

  /** The first test builds of the Android app kept them as they are. */
  function bringOver(key: string): string | null {
    const plain = browserStorage()?.getItem(key) ?? null;
    if (plain !== null && phone?.keep(key, plain)) browserStorage()?.removeItem(key);
    return plain;
  }
}
