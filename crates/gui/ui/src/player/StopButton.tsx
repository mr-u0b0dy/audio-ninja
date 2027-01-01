import { Icon } from '../components/Icon';
import type { Player } from './usePlayer';
import './player.css';

/** Ends playback. A file goes back to its start. */
export function StopButton({ player: { canStop, stop } }: { player: Player }) {
  return (
    <button
      type="button"
      className="skip-button"
      aria-label="Stop"
      disabled={!canStop}
      onClick={stop}
    >
      <Icon name="stop" size={18} />
    </button>
  );
}
