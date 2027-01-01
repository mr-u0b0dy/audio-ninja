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
  /**
   * Make the phone a speaker of the room, or change what it plays: a `SpeakerWish` as JSON.
   * Android may ask first whether the app may show a notification.
   */
  playHere: (wish: string) => void;
  stopHere: () => void;
  /** How the phone does as a speaker: a `PhoneSpeaker` as JSON. */
  speaker: () => string;
  /**
   * Be the microphone of the next measurement. Android may ask first whether the app may record.
   * It is over after one recording, and when the app leaves the front.
   */
  listen: () => void;
  stopListening: () => void;
  /** How the phone does as a microphone: a `PhoneMicrophone` as JSON. */
  microphone: () => string;
}

export interface SpeakerWish {
  /** The daemon's address, as the page has it, and its speaker port. */
  address: string;
  port: number;
  /** As in a `Listener`: `binaural`, `stereo_zone` or `channel:<speaker id>`. */
  mode: string;
  /** The name of that speaker, for the notification. */
  speaker?: string;
  /** How late Bluetooth headphones are, if someone has set it. */
  latency_ms?: number;
}

/** From `PhoneSpeaker.kt`, and `crates/android/src/speaker.rs`. */
export interface PhoneSpeaker {
  /** `waiting`: the daemon is there and plays nothing. */
  state: 'off' | 'connecting' | 'waiting' | 'playing';
  /** Why it is off, if nobody turned it off. */
  why?: 'unplugged' | 'other_app' | 'quiet' | 'busy' | 'failed';
  /** How often it has ended. */
  ended?: number;
  error?: string | null;
  mode?: string;
  /** Where Android plays music now. */
  output?: 'bluetooth' | 'headphones' | 'phone' | 'other';
  /** Silent for a moment, such as during a call. */
  muted?: boolean;
  /** What the output needs from being handed sound until it is heard. */
  latency_ms?: number | null;
  /** How far from in time it is: later than the room if more than 0. */
  sync_error_ms?: number | null;
  /** The loudest it played lately, 0 to 1. */
  peak?: number;
  packets?: number;
}

/** From `PhoneMicrophone.kt`. */
export interface PhoneMicrophone {
  /** `ready`: the daemon can measure with it now. */
  state: 'off' | 'asking' | 'connecting' | 'ready' | 'recording';
  /** Why it is off, if nobody turned it off. */
  why?: 'done' | 'refused' | 'lost' | 'old_daemon' | 'left' | 'unused' | 'failed';
  /** The `input_device` of a measurement with this phone. */
  id: string;
  /** How often it has ended by itself. */
  ended: number;
}

export type PhoneNetwork = 'ok' | 'offline' | 'blocked';

export const phoneApp = (): PhoneBridge | undefined =>
  (window as { AudioNinjaAndroid?: PhoneBridge }).AudioNinjaAndroid;
