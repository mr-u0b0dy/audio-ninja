import { useState } from 'react';

import { useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import { sentence } from '../../calibration/run';
import type { Result, RunStatus } from '../../calibration/run';
import { autoChannels, changeRoutes } from '../../room/wiring';
import { href } from '../../shell/router';
import { download } from '../room/download';
import type { Action } from '../room/useAction';
import { formatDb, formatNumber, listNames } from '../room/words';
import { ResponsePlot } from './ResponsePlot';
import { useWiringSource } from './useWiringSource';

/** What was measured and what would change. Nothing does until Apply. */
export function Review({
  status,
  speakers,
  stale,
  disabled,
  action,
  onAgain,
}: {
  status: RunStatus;
  speakers: readonly Schemas['LayoutSpeaker'][];
  stale: boolean;
  disabled: boolean;
  action: Action;
  onAgain: () => void;
}) {
  const store = useDaemonStore();
  const source = useWiringSource({ speakers: [...speakers] });
  const { results, warnings, applied } = status;
  const [selected, setSelected] = useState(
    () => (results.find((r) => r.peq.length) ?? results[0])?.speaker_id,
  );
  const nameOf = (id: string) => speakers.find((s) => s.id === id)?.name ?? id;
  const shown = results.find((r) => r.speaker_id === selected);
  const repeats = status.request?.repeats ?? 1;
  const automatic = source?.speakers.routing_mode === 'auto';

  /*
   * Wired automatically, there are no routes to put the corrections in. The daemon would write
   * some in the layout's order, but it plays by position (`auto_channels`), which can differ:
   * on 7.1 the sides and backs would swap. So the routes that play now are written down first.
   */
  const written = source && automatic ? changeRoutes(source, '', NO_CHANGE) : null;
  const inOrder = !source || autoChannels(source).every((channel, i) => channel === i);
  const canExport = !automatic || inOrder;

  const apply = () =>
    void action.run('apply the corrections', async () => {
      if (written) {
        await store.api.post('/routing', { body: { routes: written.routes } });
      }
      await store.api.post('/calibration/apply');
    });
  const save = () =>
    void action.run('export the corrections', async () => {
      const text = await store.api.getText('/calibration/export');
      download('audio-ninja-room.yml', text, 'application/yaml');
    });

  return (
    <>
      {stale ? (
        <div className="calibrate-note">
          The speakers have changed since this was measured, so it can’t be used. Measure again.
        </div>
      ) : null}
      {warnings.length ? (
        <div className="calibrate-note">
          <h2>Check before you use this</h2>
          <ul>
            {warnings.map((warning) => (
              <li key={warning}>{sentence(warning, speakers)}</li>
            ))}
          </ul>
        </div>
      ) : null}

      <div className="calibrate-columns calibrate-columns--review">
        <section className="calibrate-part" aria-labelledby="calibrate-results">
          <h2 id="calibrate-results">Corrections</h2>
          <p>
            Each speaker waits for the farthest one and is turned down to the quietest. EQ takes out
            the peaks the room adds to the bass.
          </p>
          <ul className="calibrate-results">
            {results.map((result) => (
              <li key={result.speaker_id}>
                <button
                  type="button"
                  aria-pressed={result.speaker_id === selected}
                  onClick={() => {
                    setSelected(result.speaker_id);
                  }}
                >
                  <span>{nameOf(result.speaker_id)}</span>
                  <span className="calibrate-hint tabular">{describeResult(result)}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>

        {shown ? (
          <section
            className="calibrate-part"
            aria-label={`Response of ${nameOf(shown.speaker_id)}`}
          >
            <h2>{nameOf(shown.speaker_id)}</h2>
            <ResponsePlot
              result={shown}
              name={nameOf(shown.speaker_id)}
              rate={status.sample_rate ?? 48_000}
            />
            <p>
              {shown.peq.length
                ? `Peaks taken down: ${shown.peq.map(describeBand).join(', ')}.`
                : 'No peaks to take down, so no EQ.'}
              {shown.snr_db === null
                ? null
                : ` The tone stood ${formatNumber(shown.snr_db, 0)} dB above the noise.`}
              {shown.sweeps_used < repeats
                ? ` ${shown.sweeps_used} of its ${repeats} tones were used: a sudden noise spoiled the rest.`
                : null}
            </p>
          </section>
        ) : null}
      </div>

      <div className="calibrate-end">
        <div role="status">
          {applied ? (
            <p>
              <strong>The corrections are in use.</strong> You can see them in{' '}
              <a href={href('room')}>Room</a>, speaker by speaker.
            </p>
          ) : null}
        </div>
        {!applied && !stale ? (
          <p>
            Applying replaces the delay, trim and EQ of these speakers.
            {written?.silenced.length
              ? ` ${listNames(written.silenced.map(nameOf))} will be silent: there is no channel left, and the others stop playing that part.`
              : null}
            {canExport ? null : ' You can export them once they are applied.'}
          </p>
        ) : null}
        <button type="button" className="button" disabled={disabled} onClick={onAgain}>
          Measure again
        </button>
        <button
          type="button"
          className="button"
          disabled={disabled || action.busy || stale || !canExport}
          onClick={save}
        >
          Export for CamillaDSP
        </button>
        {applied ? null : (
          <button
            type="button"
            className="button button--main"
            disabled={disabled || action.busy || stale || !source}
            onClick={apply}
          >
            Apply
          </button>
        )}
      </div>
    </>
  );
}

/** For `changeRoutes`: write the routes down and change none of them. */
const NO_CHANGE = { sinkId: null, channel: 0, trimDb: 0, delayMs: 0 };

/** "2.5 ms · −3.0 dB · 2 EQ bands". */
function describeResult({ delay_ms, trim_db, peq }: Result): string {
  const parts = [`${formatNumber(delay_ms, 1)} ms`, formatDb(trim_db)];
  if (peq.length) parts.push(`${peq.length} EQ ${peq.length === 1 ? 'band' : 'bands'}`);
  return parts.join(' · ');
}

const describeBand = ({ freq_hz = 0, gain_db = 0 }: Result['peq'][number]): string =>
  `${formatNumber(freq_hz, 0)} Hz by ${formatNumber(Math.abs(gain_db), 1)} dB`;
