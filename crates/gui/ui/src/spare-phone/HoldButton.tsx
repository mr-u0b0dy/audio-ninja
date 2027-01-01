import { useEffect, useRef, useState } from 'react';

/** Long enough that nobody does it by mistake. */
export const HOLD_MS = 2_000;

/**
 * A button that has to be held: with a finger, or with Enter or the space bar. A short press says
 * so. With a screen reader, that is a double tap that stays.
 */
export function HoldButton({ children, onHeld }: { children: string; onHeld: () => void }) {
  const [holding, setHolding] = useState(false);
  const [short, setShort] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  const begin = () => {
    if (timer.current !== undefined) return;
    setHolding(true);
    setShort(false);
    timer.current = setTimeout(() => {
      timer.current = undefined;
      setHolding(false);
      onHeld();
    }, HOLD_MS);
  };
  const end = () => {
    if (timer.current === undefined) return;
    clearTimeout(timer.current);
    timer.current = undefined;
    setHolding(false);
    setShort(true);
  };
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );

  const isKey = (key: string) => key === 'Enter' || key === ' ';
  return (
    <div className="hold">
      <button
        type="button"
        className={holding ? 'button hold__button hold__button--held' : 'button hold__button'}
        onPointerDown={begin}
        onPointerUp={end}
        onPointerLeave={end}
        onPointerCancel={end}
        onKeyDown={(event) => {
          if (isKey(event.key)) begin();
        }}
        onKeyUp={(event) => {
          if (isKey(event.key)) end();
        }}
        onBlur={end}
        onContextMenu={(event) => {
          // What Android makes of a long press.
          event.preventDefault();
        }}
      >
        {children}
      </button>
      <p className="hold__hint" role="status">
        {short ? 'Hold it for two seconds.' : ''}
      </p>
    </div>
  );
}
