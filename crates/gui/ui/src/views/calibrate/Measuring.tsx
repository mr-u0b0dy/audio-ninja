import type { Schemas } from '../../api';
import { turnOf } from '../../calibration/run';
import type { RunStatus } from '../../calibration/run';

/** Whose tone plays, how far along it is, and who has had their turn. */
export function Measuring({
  status,
  speakers,
}: {
  status: RunStatus;
  speakers: readonly Schemas['LayoutSpeaker'][];
}) {
  const turn = turnOf(status);
  const working = status.state === 'analyzing';
  const nameOf = (id: string) => speakers.find((s) => s.id === id)?.name ?? id;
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
            {working ? 'Working out the corrections' : turn ? nameOf(turn.id) : 'Quiet, please'}
          </p>
        </div>
        <p>
          {working
            ? 'You can make noise again.'
            : turn?.again
              ? 'The first speaker plays again, to check that nothing moved. Keep the room quiet a little longer.'
              : 'A rising tone plays from this speaker. Keep the room quiet and the microphone at your listening seat, pointing up.'}
        </p>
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
                {turn?.id === id ? 'Playing now' : index < had ? 'Recorded' : null}
              </span>
            </li>
          ))}
        </ul>
        <p className="calibrate-hint">The results come when all are recorded.</p>
      </section>
    </div>
  );
}
