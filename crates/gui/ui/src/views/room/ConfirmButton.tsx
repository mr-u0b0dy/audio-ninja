import { useEffect, useRef, useState } from 'react';

/** A button for what can't be undone: it asks first, in the same place. */
export function ConfirmButton({
  children,
  question,
  confirm,
  disabled = false,
  onConfirm,
}: {
  children: string;
  question: string;
  /** What the second button says: the act, not "OK". */
  confirm: string;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const asked = useRef(false);
  const opener = useRef<HTMLButtonElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (asking) cancel.current?.focus();
    else if (asked.current) opener.current?.focus();
    asked.current = asking;
  }, [asking]);

  if (!asking) {
    return (
      <button
        ref={opener}
        type="button"
        className="button"
        disabled={disabled}
        onClick={() => {
          setAsking(true);
        }}
      >
        {children}
      </button>
    );
  }
  return (
    <div className="room-confirm" role="group" aria-label={children}>
      <p role="alert">{question}</p>
      <button
        type="button"
        className="button button--danger"
        disabled={disabled}
        onClick={() => {
          setAsking(false);
          onConfirm();
        }}
      >
        {confirm}
      </button>
      <button
        ref={cancel}
        type="button"
        className="button"
        onClick={() => {
          setAsking(false);
        }}
      >
        Cancel
      </button>
    </div>
  );
}
