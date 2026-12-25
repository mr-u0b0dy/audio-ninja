import { Icon } from '../components/Icon';
import type { Player } from './usePlayer';
import './player.css';

/** To the previous or next item of the queue. */
export function SkipButton({
  player: { canSkip, skip },
  to,
}: {
  player: Player;
  to: 'previous' | 'next';
}) {
  return (
    <button
      type="button"
      className="skip-button"
      aria-label={to === 'next' ? 'Next' : 'Previous'}
      disabled={!canSkip[to]}
      onClick={() => {
        skip(to);
      }}
    >
      <Icon name={to} size={18} />
    </button>
  );
}
