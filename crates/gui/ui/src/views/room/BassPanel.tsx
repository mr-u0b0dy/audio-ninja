import { useId } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import type { LayoutSpeaker } from '../../room/layoutDraft';
import { NumberField } from './NumberField';
import { useAction } from './useAction';
import { formatDb, formatNumber } from './words';

/** From the daemon: `POST /bass` takes these numbers and no others. */
const CROSSOVER = { min: 40, max: 250 } as const;
const LFE_GAIN = { min: -20, max: 15 } as const;
/** What a speaker is until somebody says otherwise. */
const DEFAULT = { size: 'large', crossover_hz: 80 } as const;

/**
 * Where the selected speaker's bass plays, and the subwoofers. This belongs to the speakers, as
 * the wiring does, not to one layout: a change applies at once and there is nothing to save.
 */
export function BassPanel({
  speaker,
  subwoofers,
  known,
}: {
  speaker: LayoutSpeaker;
  subwoofers: readonly LayoutSpeaker[];
  /** The daemon has this speaker, in the layout in use or a saved one. */
  known: boolean;
}) {
  const id = useId();
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const settings = useDaemonState((s) => s.config?.bass?.settings);
  const routes = useDaemonState((s) => s.speakers?.routes);
  const action = useAction();
  // A daemon from before bass management.
  if (!settings) return null;

  type Body = Parameters<typeof store.api.post<'/bass'>>[1]['body'];
  const set = (body: Body) =>
    void action.run('change the bass', () => store.api.post('/bass', { body }));
  const bass = settings.speakers?.find((s) => s.speaker_id === speaker.id) ?? DEFAULT;
  const hz = `${formatNumber(bass.crossover_hz, 0)} Hz`;

  return (
    <>
      <h2>Bass</h2>
      {action.problem ? (
        <p className="room-field__problem" role="alert">
          {action.problem}
        </p>
      ) : null}
      {speaker.kind === 'subwoofer' ? null : !known ? (
        <p className="room-hint">Save the layout to set where this speaker’s bass plays.</p>
      ) : (
        <>
          <div className="room-field">
            <label htmlFor={`${id}-size`}>This speaker</label>
            <select
              id={`${id}-size`}
              value={bass.size}
              disabled={!live || action.busy}
              onChange={(event) => {
                const size = event.target.value as Schemas['SpeakerSize'];
                set({ speakers: [{ id: speaker.id, size }] });
              }}
            >
              <option value="large">Large, plays all its bass</option>
              <option value="small">Small, below {hz} goes to the subs</option>
            </select>
          </div>
          {bass.size === 'small' ? (
            <NumberField
              key={`crossover-${speaker.id}`}
              label="Crossover"
              value={bass.crossover_hz}
              unit=" Hz"
              {...CROSSOVER}
              step={5}
              onChange={(crossover_hz) => {
                set({ speakers: [{ id: speaker.id, crossover_hz }] });
              }}
            />
          ) : null}
        </>
      )}
      {subwoofers.length ? (
        <>
          <h3 id={`${id}-subs`}>Subwoofers</h3>
          <ul className="editor-subs" aria-labelledby={`${id}-subs`}>
            {subwoofers.map((sub) => (
              <li key={sub.id}>
                <span>{sub.name}</span>
                <span className="room-muted">{levelOf(routes, sub.id)}</span>
              </li>
            ))}
          </ul>
          <p className="room-hint">Calibration sets each one’s level and delay.</p>
        </>
      ) : (
        <p className="room-hint">
          Without a subwoofer, the large speakers at the front play the bass.
        </p>
      )}
      <NumberField
        key="lfe-gain"
        label="LFE channel"
        value={settings.lfe_gain_db}
        unit=" dB"
        {...LFE_GAIN}
        step={1}
        digits={1}
        onChange={(lfe_gain_db) => {
          set({ lfe_gain_db });
        }}
      />
      <p className="room-hint">
        10 dB louder is how cinema sound is mixed. Choose 0 when an AV receiver adds it. Changes
        here apply at once, in every layout.
      </p>
    </>
  );
}

/** "+1.5 dB · 3.2 ms", from its wiring. */
function levelOf(routes: readonly Schemas['Route'][] | undefined, id: string): string {
  const route = routes?.find((r) => r.speaker_id === id);
  if (!route) return 'Not set';
  return `${formatDb(route.trim_db ?? 0)} · ${formatNumber(route.delay_ms ?? 0, 1)} ms`;
}
