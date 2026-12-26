import { useId } from 'react';

import type { Layer } from '../../room/geometry';
import { LIMITS } from '../../room/layoutDraft';
import type { LayoutSpeaker, Position } from '../../room/layoutDraft';
import { BassPanel } from './BassPanel';
import { NumberField } from './NumberField';

const LAYERS: [Layer, string][] = [
  ['ear', 'Ear level'],
  ['height', 'Height'],
  ['low', 'Low'],
  ['sub', 'Subwoofers'],
];

/** Everything about the selected speaker that the plan can't show or set exactly. */
export function SpeakerPanel({
  speaker,
  subwoofers,
  known,
  positions,
  taken,
  nameField,
  onChange,
  onPosition,
  onRemove,
}: {
  speaker: LayoutSpeaker;
  /** The layout's. */
  subwoofers: readonly LayoutSpeaker[];
  /** The daemon has this speaker already. */
  known: boolean;
  positions: readonly Position[];
  /** Labels of the other speakers: each place is for one. */
  taken: ReadonlySet<string>;
  nameField: React.Ref<HTMLInputElement>;
  onChange: (change: Partial<LayoutSpeaker>) => void;
  onPosition: (position: Position | null) => void;
  /** Left out for the last speaker. */
  onRemove?: (() => void) | undefined;
}) {
  const id = useId();
  const { label } = speaker;
  const standard = positions.some((p) => p.label === label);
  return (
    <>
      <div className="room-field">
        <label htmlFor={`${id}-name`}>Name</label>
        <input
          ref={nameField}
          id={`${id}-name`}
          value={speaker.name}
          maxLength={LIMITS.name}
          autoComplete="off"
          onChange={(event) => {
            onChange({ name: event.target.value });
          }}
        />
      </div>
      <div className="room-field">
        <label htmlFor={`${id}-position`}>Standard position</label>
        <select
          id={`${id}-position`}
          value={label ?? ''}
          aria-describedby={`${id}-position-hint`}
          onChange={(event) => {
            onPosition(positions.find((p) => p.label === event.target.value) ?? null);
          }}
        >
          <option value="">None, a place of its own</option>
          {label !== undefined && !standard ? <option value={label}>{label}</option> : null}
          {LAYERS.map(([layer, title]) => (
            <optgroup key={layer} label={title}>
              {positions
                .filter((p) => p.layer === layer)
                .map((p) => (
                  <option key={p.label} value={p.label} disabled={taken.has(p.label)}>
                    {p.name} ({p.label})
                  </option>
                ))}
            </optgroup>
          ))}
        </select>
        <p id={`${id}-position-hint`} className="room-hint">
          {label === undefined
            ? 'Choosing one moves the speaker there.'
            : 'Content made for this spot plays here directly. Choosing another moves the speaker.'}
        </p>
      </div>
      <div className="editor-place">
        <NumberField
          key={`azimuth-${speaker.id}`}
          label="Angle"
          value={speaker.azimuth}
          unit="°"
          {...LIMITS.azimuth}
          step={1}
          onChange={(azimuth) => {
            onChange({ azimuth });
          }}
        />
        <NumberField
          key={`elevation-${speaker.id}`}
          label="Height"
          value={speaker.elevation}
          unit="°"
          {...LIMITS.elevation}
          step={1}
          onChange={(elevation) => {
            onChange({ elevation });
          }}
        />
        <NumberField
          key={`distance-${speaker.id}`}
          label="Distance"
          value={speaker.distance}
          unit=" m"
          {...LIMITS.distance}
          step={0.1}
          digits={2}
          onChange={(distance) => {
            onChange({ distance });
          }}
        />
      </div>
      <p className="room-hint">
        From your seat: 0° is straight ahead, minus is left. Height is up from ear level.
      </p>
      <label className="editor-check">
        <input
          type="checkbox"
          checked={speaker.kind === 'subwoofer'}
          disabled={label?.startsWith('LFE') ?? false}
          onChange={(event) => {
            onChange({ kind: event.target.checked ? 'subwoofer' : 'full_range' });
          }}
        />
        Subwoofer
      </label>
      <BassPanel speaker={speaker} subwoofers={subwoofers} known={known} />
      {onRemove ? (
        <button type="button" className="button button--danger editor__last" onClick={onRemove}>
          Remove speaker
        </button>
      ) : null}
    </>
  );
}
