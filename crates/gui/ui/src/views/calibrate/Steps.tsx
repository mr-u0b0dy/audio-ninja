import { STEPS } from '../../calibration/run';

/** Where in the four steps you are. `now` counts from 0; 4 is all done. */
export function Steps({ now }: { now: number }) {
  return (
    <ol className="calibrate-steps" aria-label="Steps">
      {STEPS.map((title, index) => {
        const state = index < now ? 'done' : index === now ? 'now' : null;
        return (
          <li key={title} data-state={state} aria-current={state === 'now' ? 'step' : undefined}>
            <span className="calibrate-steps__number">
              Step {index + 1}
              {state ? ` · ${state}` : null}
            </span>
            <span className="calibrate-steps__title">{title}</span>
          </li>
        );
      })}
    </ol>
  );
}
