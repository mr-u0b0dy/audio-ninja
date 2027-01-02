import { useId } from 'react';

import { Slider } from '../../components/Slider';
import { BANDS, FLAT, describeTone, formatGain, isFlat } from '../../sound/settings';
import type { Tone } from '../../sound/settings';
import type { SoundControls } from './controls';

/** Bass, treble and the equalizer: the listener's taste, apart from the room correction. */
export function ToneSection({ settings, change, disabled }: SoundControls) {
  const id = useId();
  // An older daemon doesn't have it.
  if (!settings.tone) return null;
  const tone: Tone = { ...FLAT, ...settings.tone };
  // Who moves a slider wants to hear it.
  const set = (part: Partial<Tone>) => {
    change({ tone: { ...tone, enabled: true, ...part } });
  };
  const gain = (label: string, db: number, onChange: (db: number) => void) => (
    <Slider
      key={label}
      label={label}
      text={formatGain(db)}
      value={db}
      min={-12}
      max={12}
      disabled={disabled}
      onChange={onChange}
    />
  );

  return (
    <section className="sound-section" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>Tone</h2>
      <div className="sound-tone">
        {gain('Bass', tone.bass_db, (bass_db) => {
          set({ bass_db });
        })}
        {gain('Treble', tone.treble_db, (treble_db) => {
          set({ treble_db });
        })}
      </div>
      <details className="sound-equalizer">
        <summary>Equalizer{tone.equalizer_db.some((db) => db !== 0) ? ': set' : ''}</summary>
        <div className="sound-tone sound-tone--bands">
          {BANDS.map((band, index) =>
            gain(band, tone.equalizer_db[index] ?? 0, (db) => {
              set({ equalizer_db: tone.equalizer_db.map((old, i) => (i === index ? db : old)) });
            }),
          )}
        </div>
      </details>
      <div className="sound-tone__actions">
        <label className="sound-check">
          <input
            type="checkbox"
            checked={tone.enabled}
            disabled={disabled}
            onChange={(event) => {
              set({ enabled: event.target.checked });
            }}
          />
          Tone controls on
        </label>
        <button
          type="button"
          className="button"
          disabled={disabled || isFlat(tone)}
          onClick={() => {
            set(FLAT);
          }}
        >
          Set all to 0
        </button>
      </div>
      <p className="sound-hint">
        {tone.enabled || isFlat(tone)
          ? 'For everything that plays, on speakers and headphones. The room correction stays as it is.'
          : `Nothing is changed now. Turned on: ${describeTone({ ...tone, enabled: true })}.`}
      </p>
    </section>
  );
}
