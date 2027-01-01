/** The phone as a speaker, as `phone.ts` has it, for what shows it. */
import { useCallback, useEffect, useState } from 'react';

import type { PhoneBridge, PhoneSpeaker } from '../../phone';

const LOOK_EVERY_MS = 1_000;
/** Android's question about notifications can stand there for a while. */
const START_LIMIT_MS = 30_000;

/** How it does, in words. */
export function describeState({ state, muted, error }: PhoneSpeaker, port?: number | null): string {
  if (error) return `It can’t play: ${error}. It keeps trying.`;
  if (state === 'connecting') {
    return `Waiting for the computer. If it stays like this, let UDP ports ${String(port ?? 4850)} and 4851 in there.`;
  }
  if (state === 'away') return 'Silent while another app plays. It comes back afterwards.';
  if (muted) return 'Silent for the moment, such as for a call.';
  return state === 'playing' ? 'In time with the room.' : 'Ready. It joins in when music plays.';
}

/** The phone's speaker as it is now, looked at while the app is in front. */
export function useSpeaker(phone: PhoneBridge) {
  const [text, setText] = useState(() => phone.speaker());
  /** How often it had ended when someone pressed the button. */
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const now = readSpeaker(text);
  const starting = startedAt !== null && now.state === 'off' && (now.ended ?? 0) === startedAt;

  const look = useCallback(() => {
    if (!document.hidden) setText(phone.speaker());
  }, [phone]);
  useEffect(() => {
    const looking = setInterval(look, LOOK_EVERY_MS);
    return () => {
      clearInterval(looking);
    };
  }, [look]);
  useEffect(() => {
    if (!starting) return;
    const late = setTimeout(() => {
      setStartedAt(null);
    }, START_LIMIT_MS);
    return () => {
      clearTimeout(late);
    };
  }, [starting]);

  return {
    now,
    starting,
    start: (wish: object) => {
      setStartedAt(readSpeaker(phone.speaker()).ended ?? 0);
      phone.playHere(JSON.stringify(wish));
    },
    stop: () => {
      setStartedAt(null);
      phone.stopHere();
      setTimeout(look, 100);
    },
  };
}

function readSpeaker(json: string): PhoneSpeaker {
  try {
    return JSON.parse(json) as PhoneSpeaker;
  } catch {
    return { state: 'off' };
  }
}
