import { useId } from 'react';

import { MODES, modeOf } from '../../sound/settings';
import type { SoundControls } from './controls';

/** Loudness and compression together, by what you listen to. */
export function ListeningMode({ settings, change, disabled }: SoundControls) {
  const name = useId();
  const mode = modeOf(settings);
  return (
    <section className="sound-section" aria-labelledby={`${name}-title`}>
      <h2 id={`${name}-title`}>Listening mode</h2>
      <div
        className="sound-modes"
        role="radiogroup"
        aria-labelledby={`${name}-title`}
        aria-describedby={`${name}-text`}
      >
        {MODES.map(({ id, label, sets }) => (
          <label key={id}>
            <input
              type="radio"
              name={name}
              checked={mode?.id === id}
              disabled={disabled}
              onChange={() => {
                change(sets);
              }}
            />
            {label}
          </label>
        ))}
        {/* It names what the steps below make, so there is nothing to choose it for. */}
        <label>
          <input
            type="radio"
            name={name}
            checked={mode === null}
            disabled={mode !== null}
            readOnly
          />
          Custom
        </label>
      </div>
      <p id={`${name}-text`} className="sound-hint">
        {mode
          ? `${mode.text} Change the loudness or compression below and the mode becomes Custom.`
          : 'Your own loudness and compression, set below.'}
      </p>
    </section>
  );
}
