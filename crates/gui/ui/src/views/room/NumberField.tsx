import { useId, useState } from 'react';

import { formatNumber, parseNumber } from './words';

/**
 * A number with its unit in the field, such as "−45°". Up and down change it by `step`. It is
 * taken on Enter or when the field is left; what can't be taken stays, marked, with the reason.
 */
export function NumberField({
  label,
  value,
  unit,
  min,
  max,
  step,
  digits = 0,
  onChange,
}: {
  label: string;
  value: number;
  /** With the space before it, if it has one: "°", " m". */
  unit: string;
  min: number;
  max: number;
  step: number;
  /** Decimals shown at most; `value` keeps all it has until it is changed. */
  digits?: number;
  onChange: (value: number) => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  const shown = `${formatNumber(value, digits)}${unit}`;

  function take() {
    if (typed === null) return;
    const next = parseNumber(typed, unit);
    if (next === null || next < min || next > max) {
      setBad(true);
      return;
    }
    setTyped(null);
    setBad(false);
    if (typed !== shown) onChange(next);
  }

  return (
    <div className="room-field">
      <label htmlFor={id}>{label}</label>
      <input
        id={id}
        autoComplete="off"
        value={typed ?? shown}
        aria-invalid={bad}
        aria-describedby={bad ? `${id}-problem` : undefined}
        onChange={(event) => {
          setTyped(event.target.value);
          setBad(false);
        }}
        onBlur={take}
        onKeyDown={(event) => {
          if (event.key === 'Enter') take();
          const by = { ArrowUp: step, ArrowDown: -step }[event.key];
          if (by === undefined) return;
          event.preventDefault();
          setTyped(null);
          setBad(false);
          const next = Math.min(max, Math.max(min, value + by));
          onChange(Number(next.toFixed(digits)));
        }}
      />
      {bad ? (
        <p id={`${id}-problem`} className="room-field__problem" role="alert">
          {formatNumber(min, digits)} to {formatNumber(max, digits)}
          {unit}
        </p>
      ) : null}
    </div>
  );
}
