import { useId } from 'react';
import type { ReactNode } from 'react';

import { useDaemonState } from '../../api';
import { Slider } from '../../components/Slider';
import { href } from '../../shell/router';
import {
  COMPRESSION,
  FLAT,
  describeCorrection,
  describeTone,
  loudnessAt,
  lufsOf,
} from '../../sound/settings';
import type { Compression } from '../../sound/settings';
import { formatNumber } from '../room/words';
import { EarsField } from './EarsField';
import { MixStep } from './MixStep';
import type { SoundControls } from './controls';

/** Where the target starts when loudness is switched on: television's. */
const FIRST_TARGET = -23;

/** The steps in the order the engine takes them. */
export function SignalChain({ settings, change, disabled, onProblem }: SoundControls) {
  const id = useId();
  const speakers = useDaemonState((s) => s.speakers);
  const lufs = lufsOf(settings.loudness);
  const correction = speakers && describeCorrection(speakers);

  return (
    <section className="sound-section" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>What happens to the sound, in order</h2>
      <ol className="sound-steps">
        <Step title="Mix">
          <MixStep disabled={disabled} onProblem={onProblem} />
        </Step>

        <Step title="Loudness">
          <div className="sound-field">
            <label htmlFor={`${id}-drc`}>Compression</label>
            <select
              id={`${id}-drc`}
              value={settings.drc ?? ''}
              disabled={disabled}
              onChange={(event) => {
                change({ drc: (event.target.value || null) as Compression | null });
              }}
            >
              <option value="">Off</option>
              {Object.entries(COMPRESSION).map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </div>
          <Check
            label="Same loudness for every title"
            checked={lufs !== null}
            disabled={disabled}
            onChange={(on) => {
              change({ loudness: on ? loudnessAt(FIRST_TARGET) : null });
            }}
          />
          {lufs === null ? null : (
            <Slider
              label="Target"
              text={`${formatNumber(lufs, Number.isInteger(lufs) ? 0 : 1)} LUFS`}
              value={lufs}
              min={-31}
              max={-10}
              disabled={disabled}
              onChange={(target) => {
                change({ loudness: loudnessAt(target) });
              }}
            />
          )}
        </Step>

        {settings.tone ? (
          <Step title="Tone">
            <p>{describeTone({ ...FLAT, ...settings.tone })}</p>
            <p className="sound-hint">Bass, treble and the equalizer, set above.</p>
          </Step>
        ) : null}

        <Step title="Spread">
          <div className="sound-field">
            <label htmlFor={`${id}-spread`}>Stereo sources</label>
            <select
              id={`${id}-spread`}
              value={settings.spread}
              disabled={disabled || settings.binaural}
              onChange={(event) => {
                change({ spread: event.target.value === 'fill' ? 'fill' : 'front' });
              }}
            >
              <option value="front">Front speakers</option>
              <option value="fill">Fill the room</option>
            </select>
          </div>
          <p className="sound-hint">
            {settings.binaural
              ? 'Headphones have no room to fill.'
              : 'How stereo radio and phone audio spread to all speakers.'}
          </p>
        </Step>

        <Step title="Output">
          <Slider
            label="Headroom"
            text={`${formatNumber(-settings.headroom_db, Number.isInteger(settings.headroom_db) ? 0 : 1)} dB`}
            value={-settings.headroom_db}
            min={-12}
            max={-1}
            disabled={disabled}
            onChange={(ceiling) => {
              change({ headroom_db: -ceiling });
            }}
          />
          <Check
            label="Headphones mode"
            checked={settings.binaural}
            disabled={disabled}
            onChange={(binaural) => {
              change({ binaural });
            }}
          />
          <p className="sound-hint">
            {settings.binaural
              ? 'Everything plays the headphone mix now, speakers too. Turn it off to hear the room.'
              : 'Renders the room for headphones on the daemon’s output, mixed down for two ears.'}
          </p>
          <EarsField settings={settings} {...{ change, disabled, onProblem }} />
        </Step>

        <Step title="Room correction">
          <p>{correction ? 'On' : 'Not set'}</p>
          <p className="sound-hint">
            {correction ?? 'Measure the room with a microphone to line the speakers up.'}
          </p>
          <a className="sound-link" href={href('calibrate')}>
            {correction ? 'Recalibrate' : 'Calibrate'}
          </a>
        </Step>
      </ol>
    </section>
  );
}

function Step({ title, children }: { title: string; children: ReactNode }) {
  return (
    <li>
      <span className="sound-hint sound-step__number" aria-hidden="true" />
      <h3>{title}</h3>
      {children}
    </li>
  );
}

function Check({
  label,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="sound-check">
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => {
          onChange(event.target.checked);
        }}
      />
      {label}
    </label>
  );
}
