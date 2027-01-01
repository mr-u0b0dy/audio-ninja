import { ErrorBanner } from '../components/ErrorBanner';
import { Cover } from '../player/Cover';
import { PlayButton } from '../player/PlayButton';
import { Progress } from '../player/Progress';
import { StopButton } from '../player/StopButton';
import { VolumeSlider } from '../player/VolumeSlider';
import { usePlayKey } from '../player/usePlayKey';
import { usePlayer } from '../player/usePlayer';
import { href } from './router';

/** What is playing, on every view but Now playing. The phone's has no room for the rest. */
export function MiniPlayer({ phone }: { phone: boolean }) {
  const player = usePlayer();
  usePlayKey(player);
  const { now, volume, problem, dismiss } = player;
  return (
    <section className="mini-player" aria-label="Player">
      {problem ? <ErrorBanner onDismiss={dismiss}>{problem}</ErrorBanner> : null}
      <div className="mini-player__bar">
        <PlayButton player={player} />
        {phone ? null : <StopButton player={player} />}
        <a className="mini-player__now" href={href('now-playing')}>
          <Cover artwork={now?.artwork} size="mini" />
          <span className="mini-player__words">
            <span className="mini-player__title">{now?.title ?? 'Nothing playing'}</span>
            {now ? <span className="mini-player__detail">{now.artist ?? now.detail}</span> : null}
          </span>
        </a>
        {phone ? null : (
          <>
            <Progress />
            <VolumeSlider volume={volume} />
          </>
        )}
      </div>
    </section>
  );
}
