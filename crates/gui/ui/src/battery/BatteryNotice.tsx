import { useState } from 'react';

import { useDaemonState } from '../api';
import type { Schemas } from '../api';
import { useWiringSource } from '../room/useWiringSource';
import { wiringOf } from '../room/wiring';
import { browserStorage } from '../storage';
import { listNames } from '../views/room/words';
import { batteryOwner, isCritical, isLow } from './battery';
import { loadTold, saveTold } from './told';
import { useBatteries } from './useBatteries';
import '../components/components.css';

const NO_LAYOUT: Pick<Schemas['SpeakerLayout'], 'speakers'> = { speakers: [] };

/** What has a battery, in people's words. */
function useOwner() {
  const layout = useDaemonState((s) => s.layout) ?? NO_LAYOUT;
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const listeners = useDaemonState((s) => s.sinks?.listeners);
  const source = useWiringSource(layout);
  const wiring = source && wiringOf(source);
  return (output: string) => batteryOwner(output, { sinks, listeners, wiring });
}

/** On every view when a speaker is about to stop, until it is put away or charged. */
export function BatteryNotice() {
  const batteries = useBatteries();
  const owner = useOwner();
  const [told, setTold] = useState(() => loadTold(browserStorage()));

  // Charged since, or on its charger: the next time is another one. One that is gone stays told.
  const still = told.filter((id) => !batteries[id] || isLow(batteries[id]));
  if (still.length !== told.length) {
    setTold(still);
    saveTold(browserStorage(), still);
  }
  const ending = Object.entries(batteries).filter(
    ([id, battery]) => isCritical(battery) && !still.includes(id),
  );
  const names = ending.map(([id]) => owner(id));
  return (
    <>
      <LowAnnouncer owner={owner} />
      {ending.length ? (
        <div className="notice">
          <p role="alert">
            {listNames(names)} will stop soon.{' '}
            {ending.length === 1
              ? `Its battery is at ${ending[0]?.[1].percent}%.`
              : 'Their batteries are almost empty.'}
          </p>
          <button
            type="button"
            className="button"
            onClick={() => {
              const next = [...still, ...ending.map(([id]) => id)];
              saveTold(browserStorage(), next);
              setTold(next);
            }}
          >
            OK
          </button>
        </div>
      ) : null}
    </>
  );
}

/** Tells screen readers, politely, when a battery gets low: once, not at every percent. */
function LowAnnouncer({ owner }: { owner: (output: string) => string }) {
  const batteries = useBatteries();
  const low = Object.keys(batteries).filter((id) => batteries[id] && isLow(batteries[id]));
  return (
    <p className="visually-hidden" aria-live="polite">
      {low.length ? `Battery low: ${listNames(low.map(owner))}` : null}
    </p>
  );
}
