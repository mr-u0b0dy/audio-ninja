import { Icon } from '../components/Icon';
import type { Player } from './usePlayer';
import './player.css';

export function PlayButton({
  player: { playing, canPlay, toggle },
  size = 'small',
}: {
  player: Player;
  size?: 'small' | 'large';
}) {
  return (
    <button
      type="button"
      className={`play-button play-button--${size}`}
      aria-label={playing ? 'Pause' : 'Play'}
      disabled={!canPlay}
      onClick={toggle}
    >
      <Icon name={playing ? 'pause' : 'play'} size={size === 'large' ? 24 : 16} />
    </button>
  );
}
