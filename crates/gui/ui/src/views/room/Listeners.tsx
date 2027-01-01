import { useDaemonState } from '../../api';
import type { Schemas } from '../../api';
import { BatteryLevel } from '../../battery/BatteryLevel';
import { useBatteries } from '../../battery/useBatteries';
import { isMix } from '../../room/wiring';
import { formatNumber } from './words';

/**
 * Network speakers that ask for what they hear, headphones above all. The request is the switch:
 * they come and go by themselves, so there is nothing to turn on here.
 */
export function Listeners({ speakers }: { speakers: readonly Schemas['LayoutSpeaker'][] }) {
  const all = useDaemonState((s) => s.sinks?.listeners) ?? [];
  const batteries = useBatteries();
  const headphones = all.filter((l) => l.mode === 'binaural');
  const others = all.filter((l) => l.mode !== 'binaural');

  const row = (listener: Schemas['Listener']) => (
    <li key={listener.id} className="room-listener">
      <span className="room-zone__name">{listener.name || listener.id}</span>
      <span className="room-zone__detail">
        {describe(listener, speakers)}
        {listener.problem ? (
          <>
            {' · '}
            <span className="room-problem">{listener.problem}</span>
          </>
        ) : null}
        {batteries[listener.id] ? ' · ' : null}
        <BatteryLevel battery={batteries[listener.id]} />
      </span>
    </li>
  );

  return (
    <>
      {headphones.length ? (
        <section className="room-zones" aria-labelledby="room-headphones">
          <h2 id="room-headphones">Headphones</h2>
          <p className="room-hint">
            Each hears the whole room, every speaker from its own direction.
          </p>
          <ul className="room-listeners">{headphones.map(row)}</ul>
        </section>
      ) : null}
      {others.length ? (
        <section className="room-zones" aria-labelledby="room-choosers">
          <h2 id="room-choosers">Speakers that choose for themselves</h2>
          <p className="room-hint">
            They were started with what they play, so they need no wiring.
          </p>
          <ul className="room-listeners">{others.map(row)}</ul>
        </section>
      ) : null}
    </>
  );
}

/** "Facing 30° right", "Stereo mix", "Plays Side left". */
function describe(
  { mode, facing }: Schemas['Listener'],
  speakers: readonly Schemas['LayoutSpeaker'][],
): string {
  if (!isMix(mode)) {
    const id = mode.replace(/^channel:/, '');
    return `Plays ${speakers.find((s) => s.id === id)?.name ?? id}`;
  }
  // Facing goes round to the right, up to 360.
  const right = ((facing % 360) + 360) % 360;
  const turn = right > 180 ? right - 360 : right;
  const way =
    turn === 0
      ? 'facing the front'
      : Math.abs(turn) === 180
        ? 'facing the back'
        : `facing ${formatNumber(Math.abs(turn), 0)}° ${turn < 0 ? 'left' : 'right'}`;
  return `${mode === 'binaural' ? 'Headphone mix' : 'Stereo mix'}, ${way}`;
}
