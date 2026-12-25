/** `localStorage`, or undefined where the browser blocks even looking at it. */
export function browserStorage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}
