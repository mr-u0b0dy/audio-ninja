import { useEffect, useRef, useState } from 'react';

import { phoneApp } from '../../phone';
import type { PhoneMicrophone } from '../../phone';

const LOOK_EVERY_MS = 250;
/** To put the phone down and step back. */
export const PUT_DOWN_MS = 10_000;

/** Measures with the microphone of the phone that has this page. */
type Begin = (id: string) => Promise<boolean>;

interface Wait {
  begin: Begin;
  /** How often the microphone had ended before this. */
  ended: number;
  /** Once it listens: when the measurement begins. */
  at: number | null;
}

export interface PhoneMic {
  /** What a measurement calls it. */
  id: string;
  step: 'off' | 'connecting' | 'putting down' | 'starting';
  /** Until the measurement begins, while the phone is put down. */
  seconds: number;
  problem: Exclude<PhoneMicrophone['why'], undefined | 'done'> | null;
  /** Connects, waits until the phone is in its place, and calls `begin`. */
  measure: (begin: Begin) => void;
  cancel: () => void;
  openSettings: () => void;
}

/** The phone as a microphone, or null anywhere but in the Android app. */
export function usePhoneMic(): PhoneMic | null {
  const [phone] = useState(phoneApp);
  const [wait, setWait] = useState<Wait | null>(null);
  const [now, setNow] = useState(0);
  const [problem, setProblem] = useState<PhoneMic['problem']>(null);
  const [isStarting, setStarting] = useState(false);
  const isOpen = useRef(false);

  useEffect(() => {
    if (!phone || !wait) return;
    const look = () => {
      const { state, why, ended, id } = read(phone.microphone());
      if (state === 'off' && ended > wait.ended) {
        isOpen.current = false;
        setWait(null);
        setProblem(why === undefined || why === 'done' ? 'lost' : why);
        return;
      }
      const time = Date.now();
      setNow(time);
      if (state !== 'ready') return;
      if (wait.at === null) {
        setWait({ ...wait, at: time + PUT_DOWN_MS });
      } else if (time >= wait.at) {
        setWait(null);
        setStarting(true);
        // From here on it ends by itself, after the recording.
        isOpen.current = false;
        void wait.begin(id).then((works) => {
          setStarting(false);
          if (!works) phone.stopListening();
        });
      }
    };
    const looking = setInterval(look, LOOK_EVERY_MS);
    return () => {
      clearInterval(looking);
    };
  }, [phone, wait]);

  // Nobody waits for it any more.
  useEffect(
    () => () => {
      if (isOpen.current) phone?.stopListening();
    },
    [phone],
  );

  if (!phone) return null;
  return {
    id: read(phone.microphone()).id,
    step: isStarting
      ? 'starting'
      : !wait
        ? 'off'
        : wait.at === null
          ? 'connecting'
          : 'putting down',
    seconds: wait?.at ? Math.max(1, Math.ceil((wait.at - now) / 1000)) : 0,
    problem,
    measure: (begin) => {
      setProblem(null);
      setWait({ begin, ended: read(phone.microphone()).ended, at: null });
      isOpen.current = true;
      phone.listen();
    },
    cancel: () => {
      isOpen.current = false;
      setWait(null);
      phone.stopListening();
    },
    openSettings: phone.openSettings,
  };
}

function read(json: string): PhoneMicrophone {
  try {
    return JSON.parse(json) as PhoneMicrophone;
  } catch {
    return { state: 'off', id: '', ended: 0 };
  }
}
