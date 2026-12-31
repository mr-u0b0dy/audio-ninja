/**
 * What only the Android app can do: Android's side is `Bridge.kt` in `crates/android/`. There is
 * none in a browser, a phone's included, nor in the desktop app.
 */
export interface PhoneBridge {
  /** Colour what is around the app, the bars of the system included. */
  paint: (ground: string, dark: boolean) => void;
  /** Ask where to put a file with this text, and write it. */
  save: (name: string, type: string, text: string) => void;
  /** Open a page of our releases in the phone's browser; false if that isn't possible. */
  openReleasePage: (url: string) => boolean;
  /** The licences of all software in the app; empty if it was built without them. */
  licences: () => string;
}

export const phoneApp = (): PhoneBridge | undefined =>
  (window as { AudioNinjaAndroid?: PhoneBridge }).AudioNinjaAndroid;
