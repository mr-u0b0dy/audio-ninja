import type { Schemas } from '../../api';
import { PLACES } from '../../calibration/placement';
import type { MicPlace } from '../../calibration/placement';
import { allPlayed, isPhone, meterShare, turnOf } from '../../calibration/run';
import type { RunStatus } from '../../calibration/run';
import { formatNumber } from '../room/words';

/** Whose tone plays, how far along it is, and who has had their turn. */
export function Measuring({
  status,
  speakers,
  place = 'seat',
}: {
  status: RunStatus;
  /** Where the microphone is. */
  place?: MicPlace;
  speakers: readonly Schemas['LayoutSpeaker'][];
}) {
  const microphone = isPhone(status.request?.input_device)
    ? `the phone ${PLACES[place]}, with the app open`
    : `the microphone ${PLACES[place]}, pointing up`;
  const turn = turnOf(status);
  const working = allPlayed(status);
  const nameOf = (id: string) => speakers.find((s) => s.id === id)?.name ?? id;
  const listening = status.step === 'noise';
  const repeats = status.request?.repeats ?? 1;
  const tone =
    status.sweep !== null && repeats > 1 ? `Tone ${status.sweep} of ${repeats}` : 'Playing now';
  const percent = Math.round(status.progress * 100);
  const count = status.speakers.length;
  // Between two updates there may be nobody: what came before them is done all the same.
  const had = working ? count : (turn?.index ?? 0);

  return (
    <div className="calibrate-columns">
      <section className="calibrate-part" aria-label="Now">
        {/* Said once per speaker, not at every percent. */}
        <div role="status">
          <p className="calibrate-hint">
            {working
              ? 'Measured'
              : turn?.again
                ? 'Once more'
                : turn
                  ? `Speaker ${turn.index + 1} of ${count}`
                  : 'Getting ready'}
          </p>
          <p className="calibrate-now">
            {working
              ? place === 'seat'
                ? 'Working out the corrections'
                : 'Working out the directions'
              : turn
                ? nameOf(turn.id)
                : 'Quiet, please'}
          </p>
        </div>
        <p>
          {working
            ? 'You can make noise again.'
            : turn?.again
              ? 'The first speaker plays again, to check that nothing moved. Keep the room quiet a little longer.'
              : listening
                ? `Listening to the room first, to know its noise. Keep it quiet, and ${microphone}.`
                : `A rising tone plays from this speaker. Keep the room quiet and ${microphone}.`}
        </p>
        {status.mic ? <Microphone {...status.mic} /> : null}
        <div className="calibrate-progress">
          <span>Progress</span>
          <span className="tabular" aria-hidden="true">
            {percent}%
          </span>
          <div
            role="progressbar"
            aria-label="Progress"
            aria-valuenow={percent}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            <div style={{ width: `${percent}%` }} />
          </div>
        </div>
      </section>

      <section className="calibrate-part" aria-labelledby="calibrate-turns">
        <h2 id="calibrate-turns">Recorded so far</h2>
        <ul className="calibrate-speakers">
          {status.speakers.map((id, index) => (
            <li key={id} data-now={turn?.id === id || undefined}>
              <span>{nameOf(id)}</span>
              <span className="calibrate-hint">
                {turn?.id === id
                  ? listening
                    ? 'Listening'
                    : tone
                  : index < had
                    ? 'Recorded'
                    : null}
              </span>
            </li>
          ))}
        </ul>
        <p className="calibrate-hint">The results come when all are recorded.</p>
      </section>
    </div>
  );
}

const dbfs = (db: number): string => `${formatNumber(db, 0)} dBFS`;

/** What the microphone hears now, with a mark at the noise of the room. */
function Microphone({ level_db, noise_db }: NonNullable<RunStatus['mic']>) {
  const noise = noise_db === null ? null : dbfs(noise_db);
  return (
    <div className="calibrate-progress">
      <span>Microphone</span>
      <span className="tabular" aria-hidden="true">
        {noise ? `Room noise ${noise}` : null}
      </span>
      <div
        role="meter"
        aria-label="Microphone"
        aria-valuenow={Math.round(level_db)}
        aria-valuemin={-120}
        aria-valuemax={0}
        aria-valuetext={noise ? `${dbfs(level_db)}, room noise ${noise}` : dbfs(level_db)}
      >
        <div style={{ width: `${meterShare(level_db) * 100}%` }} />
        {noise_db === null ? null : <i style={{ left: `${meterShare(noise_db) * 100}%` }} />}
      </div>
    </div>
  );
}
