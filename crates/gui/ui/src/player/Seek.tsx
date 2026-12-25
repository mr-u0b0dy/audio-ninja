import { useCallback, useEffect, useRef, useState } from 'react';
import type { CSSProperties } from 'react';

import { useDaemonState } from '../api';
import { formatTime } from './nowPlaying';
import { Progress } from './Progress';
import type { Player } from './usePlayer';
import './player.css';

/** Seconds per arrow key. */
const STEP = 5;
/** Position updates come 4 times a second: until one can have come, keep to the place asked for. */
const SETTLE_MS = 500;
/** A held arrow key repeats: go once it rests. */
const KEY_REST_MS = 150;

/** How far along the file is, and a way to go elsewhere in it. What has no end just says "Live". */
export function Seek({ player: { seek } }: { player: Player }) {
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const file = useDaemonState((s) => s.transport?.file);
  const rate = useDaemonState((s) => s.position?.sample_rate ?? 0);
  const at = useDaemonState((s) =>
    s.position ? Math.floor(s.position.position / s.position.sample_rate) : 0,
  );
  const length = useDaemonState((s) =>
    s.position ? Math.floor(s.position.total_samples / s.position.sample_rate) : 0,
  );
  /** Where the handle was dragged to, until the daemon is there too. */
  const [wanted, setWanted] = useState<number | null>(null);
  const later = useRef<ReturnType<typeof setTimeout>>(undefined);
  const input = useRef<HTMLInputElement>(null);
  const seekable = Boolean(file) && length > 0;

  useEffect(
    () => () => {
      clearTimeout(later.current);
    },
    [],
  );

  const followAgain = useCallback(() => {
    clearTimeout(later.current);
    later.current = setTimeout(() => {
      setWanted(null);
    }, SETTLE_MS);
  }, []);

  const go = useCallback(
    async (seconds: number) => {
      clearTimeout(later.current);
      await seek(seconds * rate);
      followAgain();
    },
    [seek, rate, followAgain],
  );

  // React's onChange is the DOM's `input`, sent all along a drag. The DOM's `change` comes once,
  // when the handle is let go: the time to go there.
  useEffect(() => {
    const slider = input.current;
    if (!slider) return;
    const letGo = () => void go(Number(slider.value));
    slider.addEventListener('change', letGo);
    return () => {
      slider.removeEventListener('change', letGo);
    };
  }, [go, seekable]);

  if (!seekable) return <Progress />;
  const shown = Math.min(wanted ?? at, length);
  return (
    <div className="seek">
      <input
        ref={input}
        type="range"
        aria-label="Position"
        aria-valuetext={`${formatTime(shown)} of ${formatTime(length)}`}
        min={0}
        max={length}
        step={1}
        value={shown}
        disabled={!live}
        style={{ '--played': `${(shown / length) * 100}%` } as CSSProperties}
        onKeyDown={(event) => {
          const by = { ArrowRight: STEP, ArrowUp: STEP, ArrowLeft: -STEP, ArrowDown: -STEP }[
            event.key
          ];
          if (by === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
          event.preventDefault();
          const to = Math.min(length, Math.max(0, shown + by));
          setWanted(to);
          clearTimeout(later.current);
          later.current = setTimeout(() => void go(to), KEY_REST_MS);
        }}
        onChange={(event) => {
          clearTimeout(later.current);
          setWanted(Number(event.target.value));
        }}
        // Let go where the drag began, the DOM has no `change` to tell.
        onPointerUp={followAgain}
      />
      <span className="seek__times tabular" aria-hidden="true">
        <span>{formatTime(shown)}</span>
        <span>{formatTime(length)}</span>
      </span>
    </div>
  );
}
