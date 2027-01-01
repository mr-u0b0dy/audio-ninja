/** Whether this phone stays a speaker: `Permanent.kt` knows, and this makes the app follow. */
import { useEffect, useState, useSyncExternalStore } from 'react';

import { phoneApp } from '../phone';
import type { PhoneStay, SpeakerWish } from '../phone';

const LOOK_EVERY_MS = 1_000;
const NONE: PhoneStay = {
  on: false,
  name: '',
  runs_in_the_dark: false,
  starts_by_itself: false,
  locked: false,
  charging: false,
};

const listeners = new Set<() => void>();

export function readStay(): PhoneStay {
  try {
    return { ...NONE, ...(JSON.parse(phoneApp()?.staying() ?? '{}') as Partial<PhoneStay>) };
  } catch {
    return NONE;
  }
}

/** From now on, and after each restart of the phone. */
export function stay(wish: SpeakerWish): void {
  phoneApp()?.stay(JSON.stringify(wish));
  tell();
}

/** It ends a moment later: Android does that on another thread. */
export function leave(): void {
  phoneApp()?.leave();
  setTimeout(tell, 100);
}

function tell() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useStay(): boolean {
  return useSyncExternalStore(subscribe, () => readStay().on);
}

/** The same with what Android allows, looked at while the app is in front. */
export function useStayDetails(): PhoneStay {
  const [now, setNow] = useState(readStay);
  useEffect(() => {
    const looking = setInterval(() => {
      if (!document.hidden) setNow(readStay());
    }, LOOK_EVERY_MS);
    return () => {
      clearInterval(looking);
    };
  }, []);
  return now;
}
