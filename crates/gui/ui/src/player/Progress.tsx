import { useDaemonState } from '../api';
import { formatTime } from './nowPlaying';
import './player.css';

/** How far along the file is; "Live" for what has no end. `Seek` can also move it. */
export function Progress() {
  const seconds = useDaemonState((s) =>
    s.position ? Math.floor(s.position.position / s.position.sample_rate) : undefined,
  );
  const length = useDaemonState((s) =>
    s.position ? s.position.total_samples / s.position.sample_rate : undefined,
  );
  const live = useDaemonState((s) => Boolean(s.transport?.live ?? s.transport?.stream));
  // What a phone sends has an end, though not one that shows here.
  const sent = useDaemonState((s) => Boolean(s.receivers?.active));
  const loaded = useDaemonState((s) => Boolean(s.transport?.file));

  if (live && !sent) return <span className="progress progress--live">Live</span>;
  if (!loaded || seconds === undefined || !length) return null;
  const percent = Math.min(100, (seconds / length) * 100);
  return (
    <div className="progress">
      <div
        className="progress__track"
        role="progressbar"
        aria-label="Position"
        aria-valuenow={Math.round(percent)}
        aria-valuetext={`${formatTime(seconds)} of ${formatTime(length)}`}
      >
        <div className="progress__fill" style={{ width: `${percent}%` }} />
      </div>
      <span className="progress__time tabular" aria-hidden="true">
        {formatTime(seconds)} / {formatTime(length)}
      </span>
    </div>
  );
}
