import { usePeak } from '../../sound/peak';
import { formatNumber } from '../room/words';

/** The one figure the daemon measures live. Loudness and gain reduction join it when it sends them. */
export function LivePeak() {
  const peak = usePeak();
  return (
    <section className="sound-live" aria-label="Live level">
      <div>
        <span className="sound-hint">Peak</span>
        <span className="sound-live__value tabular">
          {peak === undefined
            ? '—'
            : peak === -Infinity
              ? 'Silent'
              : `${formatNumber(peak, 1)} dBFS`}
        </span>
      </div>
      <p className="sound-hint">
        {peak === undefined
          ? 'Nothing is playing.'
          : 'Measured from the audio leaving the engine, not estimated. The volume counts too.'}
      </p>
    </section>
  );
}
