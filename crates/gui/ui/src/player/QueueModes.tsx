import { Icon } from '../components/Icon';
import type { Schemas } from '../api';
import './player.css';

export type Repeat = Schemas['Repeat'];
/** A part of what `POST /queue/mode` takes. */
export type QueueMode = { shuffle: boolean } | { repeat: Repeat };

interface Props {
  queue: Schemas['QueueView'] | undefined;
  disabled: boolean;
  onChange: (mode: QueueMode) => void;
}

/** Mixes what is still to come, or gives it its order back. */
export function ShuffleButton({ queue, disabled, onChange }: Props) {
  const on = queue?.shuffle ?? false;
  return (
    <button
      type="button"
      className={on ? 'mode-button mode-button--on' : 'mode-button'}
      aria-label="Shuffle"
      aria-pressed={on}
      title={on ? 'Shuffle is on' : 'Shuffle is off'}
      disabled={disabled}
      onClick={() => {
        onChange({ shuffle: !on });
      }}
    >
      <Icon name="shuffle" size={18} />
    </button>
  );
}

/** What a press changes it to, and what it is called. */
const REPEAT: Record<Repeat, { next: Repeat; label: string }> = {
  off: { next: 'all', label: 'Repeat: off' },
  all: { next: 'one', label: 'Repeat: the queue' },
  one: { next: 'off', label: 'Repeat: this one' },
};

/** Goes round: off, the whole queue, the current item. */
export function RepeatButton({ queue, disabled, onChange }: Props) {
  const repeat = queue?.repeat ?? 'off';
  const { next, label } = REPEAT[repeat];
  return (
    <button
      type="button"
      className={repeat === 'off' ? 'mode-button' : 'mode-button mode-button--on'}
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={() => {
        onChange({ repeat: next });
      }}
    >
      <Icon name={repeat === 'one' ? 'repeat-one' : 'repeat'} size={18} />
    </button>
  );
}
