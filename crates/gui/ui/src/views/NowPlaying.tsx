import { EmptyState } from '../components/EmptyState';
import { ErrorBanner } from '../components/ErrorBanner';
import { PlayButton } from '../player/PlayButton';
import { Progress } from '../player/Progress';
import { VolumeSlider } from '../player/VolumeSlider';
import { usePlayer } from '../player/usePlayer';
import { href } from '../shell/router';
import './now-playing.css';

/** The basic controls, since the mini player is hidden here. J4 adds the room plan and the rest. */
export function NowPlaying() {
  const player = usePlayer();
  const { now, volume, problem, dismiss } = player;
  return (
    <>
      {problem ? <ErrorBanner onDismiss={dismiss}>{problem}</ErrorBanner> : null}
      <div className="view now-playing">
        {now ? (
          <>
            <p className="now-playing__detail">{now.detail}</p>
            <h1>{now.title}</h1>
            <Progress />
          </>
        ) : (
          <>
            <h1 className="visually-hidden">Now playing</h1>
            <EmptyState
              title="Nothing playing"
              action={
                <a className="button button--main" href={href('sources')}>
                  Open Sources
                </a>
              }
            >
              Pick a file, a station or another source.
            </EmptyState>
          </>
        )}
        {now || player.canPlay ? <PlayButton player={player} size="large" /> : null}
        <VolumeSlider volume={volume} />
      </div>
    </>
  );
}
