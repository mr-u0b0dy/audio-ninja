import { useId } from 'react';

import { useDaemonState } from '../api';
import { SLIDER_MIN_DB, formatVolume, sliderToDb } from './nowPlaying';
import type { Volume } from './useVolume';
import './player.css';

export function VolumeSlider({ volume: { db, set } }: { volume: Volume }) {
  const id = useId();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const text = db === undefined ? '—' : formatVolume(db);
  return (
    <div className="volume">
      <label htmlFor={id}>Volume</label>
      <input
        id={id}
        type="range"
        min={SLIDER_MIN_DB}
        max={0}
        step={1}
        value={db === undefined ? SLIDER_MIN_DB : Math.max(db, SLIDER_MIN_DB)}
        aria-valuetext={text}
        disabled={!live || db === undefined}
        onChange={(event) => {
          set(sliderToDb(Number(event.target.value)));
        }}
      />
      <span className="volume__value tabular" aria-hidden="true">
        {text}
      </span>
    </div>
  );
}
