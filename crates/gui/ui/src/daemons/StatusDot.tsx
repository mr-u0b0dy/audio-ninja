import type { Tone } from './status';
import './daemons.css';

/** Only a colour: always put the words beside it. */
export function StatusDot({ tone }: { tone: Tone }) {
  return <span className={`status-dot status-dot--${tone}`} aria-hidden="true" />;
}
