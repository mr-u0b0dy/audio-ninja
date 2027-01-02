import { useDaemonState } from '../api';
import { EmptyState } from '../components/EmptyState';
import { ErrorBanner } from '../components/ErrorBanner';
import { DaemonLink } from '../daemons/DaemonLink';
import { Cover } from '../player/Cover';
import { PlayButton } from '../player/PlayButton';
import { Seek } from '../player/Seek';
import { RepeatButton, ShuffleButton } from '../player/QueueModes';
import { SkipButton } from '../player/SkipButton';
import { StopButton } from '../player/StopButton';
import { UpNext } from '../player/UpNext';
import { VolumeSlider } from '../player/VolumeSlider';
import { describeFormat } from '../player/format';
import { usePlayKey } from '../player/usePlayKey';
import { usePlayer } from '../player/usePlayer';
import { SeatedRoomPlan } from '../room/SeatedRoomPlan';
import { href } from '../shell/router';
import { useLayout } from '../shell/useLayout';
import './now-playing.css';

/** What is playing and the room lit up by it. */
export function NowPlaying() {
  const player = usePlayer();
  usePlayKey(player);
  const { now, volume, problem, dismiss } = player;
  const format = useDaemonState((s) =>
    describeFormat(s.transport, s.layout?.speakers, s.config?.processing.binaural ?? false),
  );
  const queue = useDaemonState((s) => s.queue);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const phone = useLayout() === 'phone';
  const room = <SeatedRoomPlan key="room" />;
  return (
    <>
      {problem ? <ErrorBanner onDismiss={dismiss}>{problem}</ErrorBanner> : null}
      <div className="view now-playing">
        <div className="now-playing__main">
          {/* The phone has the room on top; the keyboard follows what the eye sees. */}
          {phone ? (
            <div key="room">
              <div className="now-playing__daemon">
                <DaemonLink />
              </div>
              <SeatedRoomPlan />
            </div>
          ) : null}
          <div key="player" className="now-playing__player">
            {now ? (
              <>
                <div className="now-playing__track">
                  <Cover artwork={now.artwork} size="large" />
                  <div className="now-playing__words">
                    <p className="now-playing__detail">{now.detail}</p>
                    <h1>{now.title}</h1>
                    {now.artist ? <p className="now-playing__artist">{now.artist}</p> : null}
                  </div>
                </div>
                {format ? <p className="now-playing__detail">{format}</p> : null}
                <Seek player={player} />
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
            {now || player.canPlay ? (
              <div className="now-playing__transport">
                <ShuffleButton queue={queue} disabled={!live} onChange={player.setMode} />
                <SkipButton player={player} to="previous" />
                <PlayButton player={player} size="large" />
                <SkipButton player={player} to="next" />
                <StopButton player={player} />
                <RepeatButton queue={queue} disabled={!live} onChange={player.setMode} />
              </div>
            ) : null}
            <VolumeSlider volume={volume} />
          </div>
          {phone ? null : room}
        </div>
        <UpNext />
      </div>
    </>
  );
}
