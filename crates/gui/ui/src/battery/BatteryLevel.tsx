import { describeBattery, isLow } from './battery';
import type { Battery } from './battery';
import './battery.css';

/** The glyph with its percent, and what to do when it is low. Nothing where none is reported. */
export function BatteryLevel({ battery }: { battery: Battery | undefined }) {
  if (!battery) return null;
  const low = isLow(battery);
  return (
    <span className={`battery${low ? ' battery--low' : ''}`}>
      <BatteryGlyph battery={battery} />
      <span aria-hidden="true">{battery.percent}%</span>
      {low ? <span> charge soon</span> : null}
    </span>
  );
}

/** How wide the charge is drawn at 100 %. */
const FULL = 15;

function BatteryGlyph({ battery }: { battery: Battery }) {
  const { percent, charging } = battery;
  return (
    <svg
      className="battery__glyph"
      width="22"
      height="12"
      viewBox="0 0 22 12"
      role="img"
      aria-label={describeBattery(battery)}
    >
      <rect className="battery__case" x="0.5" y="0.5" width="18" height="11" rx="2" />
      <rect className="battery__tip" x="19.5" y="3.5" width="2" height="5" rx="1" />
      {/* Empty still shows a line, or it would look like one that isn't known. */}
      <rect
        className="battery__charge"
        x="2"
        y="2"
        width={Math.max(1.5, (FULL * percent) / 100)}
        height="8"
        rx="1"
      />
      {charging ? <path className="battery__bolt" d="M10.8 1 6 6.8h3L8.2 11 13 5.2h-3z" /> : null}
    </svg>
  );
}
