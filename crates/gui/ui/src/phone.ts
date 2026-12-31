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
  /** Keep a text for the next start, encrypted with a key that never leaves Android's Keystore. */
  keep: (name: string, text: string) => boolean;
  /** What `keep` got under this name; empty if nothing. */
  recall: (name: string) => string;
  /**
   * `blocked`: Android 17 and newer keep an app off the home network until someone allows it.
   * `offline`: the phone isn't on Wi-Fi.
   */
  network: () => PhoneNetwork;
  /** Let Android ask whether the app may use the home network. `network` has the answer. */
  allowNetwork: () => void;
  /** The app's page in Android's settings, to allow what someone refused before. */
  openSettings: () => void;
  /**
   * The daemons that announce themselves on this Wi-Fi, as JSON: `[{"name", "address"}]`. Android
   * looks for them as long as this is called every few seconds.
   */
  found: () => string;
}
export type PhoneNetwork = 'ok' | 'offline' | 'blocked';

export const phoneApp = (): PhoneBridge | undefined =>
  (window as { AudioNinjaAndroid?: PhoneBridge }).AudioNinjaAndroid;
