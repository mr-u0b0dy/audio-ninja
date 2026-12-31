import { useEffect, useState } from 'react';

import { parseAddress } from '../api';
import { phoneApp } from '../phone';
import type { PhoneNetwork } from '../phone';

export interface FoundDaemon {
  /** The computer's name. */
  name: string;
  address: string;
}

const LOOK_EVERY_MS = 1_000;

/** The Android app's network and the daemons found on it, current while the app is in front. */
export function usePhoneNetwork(): { network: PhoneNetwork; found: readonly FoundDaemon[] } {
  const [network, setNetwork] = useState<PhoneNetwork>(() => phoneApp()?.network() ?? 'ok');
  const [found, setFound] = useState('[]');

  useEffect(() => {
    const phone = phoneApp();
    if (!phone) return;
    const look = () => {
      if (document.hidden) return;
      const now = phone.network();
      setNetwork(now);
      setFound(now === 'blocked' ? '[]' : phone.found());
    };
    look();
    const looking = setInterval(look, LOOK_EVERY_MS);
    return () => {
      clearInterval(looking);
    };
  }, []);

  return { network, found: readFound(found) };
}

/** Anything on the network can announce itself, so nothing in there is taken for granted. */
function readFound(json: string): FoundDaemon[] {
  let list: unknown;
  try {
    list = JSON.parse(json);
  } catch {
    return [];
  }
  return (Array.isArray(list) ? list : []).flatMap((entry: Partial<FoundDaemon> | null) => {
    const address = parseAddress(String(entry?.address ?? ''));
    return address ? [{ name: String(entry?.name ?? ''), address }] : [];
  });
}
