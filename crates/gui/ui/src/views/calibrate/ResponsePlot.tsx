import { PLOT, pathOf, responseOf, xOf, yOf } from '../../calibration/response';
import type { Result } from '../../calibration/run';

/** The last one has no label: "20 kHz" is too near. */
const HZ: readonly [number, string][] = [
  [100, '100 Hz'],
  [1_000, '1 kHz'],
  [10_000, ''],
];
const DB = [12, 6, 0, -6, -12, -18];

/** One speaker's frequency response, as measured and with its EQ. The list beside it has the figures. */
export function ResponsePlot({
  result,
  name,
  rate,
}: {
  result: Result;
  name: string;
  rate: number;
}) {
  const points = responseOf(result, rate);
  const { width, height } = PLOT;
  const corrected = result.peq.length > 0;
  return (
    <figure className="response">
      <div className="response__plot">
        <svg
          viewBox={`0 0 ${width} ${height}`}
          preserveAspectRatio="none"
          role="img"
          aria-label={`Frequency response of ${name}, 20 Hz to 20 kHz${corrected ? ', before and after the EQ' : ''}`}
        >
          <g className="response__grid">
            {DB.map((db) => (
              <path key={db} d={`M0 ${yOf(db)}H${width}`} data-zero={db === 0 || undefined} />
            ))}
            {HZ.map(([freq]) => (
              <path key={freq} d={`M${xOf(freq)} 0V${height}`} />
            ))}
          </g>
          <path className="response__before" d={pathOf(points, 'before')} />
          {corrected ? <path className="response__after" d={pathOf(points, 'after')} /> : null}
        </svg>
        <span className="response__db" style={{ top: `${(yOf(6) / height) * 100}%` }} aria-hidden>
          +6 dB
        </span>
        <span className="response__db" style={{ top: `${(yOf(-12) / height) * 100}%` }} aria-hidden>
          −12 dB
        </span>
      </div>
      <div className="response__axis" aria-hidden>
        <span style={{ left: 0 }}>20 Hz</span>
        {HZ.map(([freq, label]) => (
          <span key={freq} data-mid style={{ left: `${(xOf(freq) / width) * 100}%` }}>
            {label}
          </span>
        ))}
        <span style={{ right: 0 }}>20 kHz</span>
      </div>
      <figcaption>
        <span className="response__key response__key--before">Dashed: as measured</span>
        {corrected ? <span className="response__key">Solid: with the EQ</span> : null}
      </figcaption>
    </figure>
  );
}
