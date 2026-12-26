import { useDaemonState } from '../api';
import { describeNowPlaying } from '../player/nowPlaying';

/** Tells screen readers, politely, when something else starts playing. Never levels or times. */
export function Announcer() {
  const playing = useDaemonState((s) =>
    s.transport?.transport_state === 'Playing'
      ? describeNowPlaying(s.transport, s.queue, s.receivers, s.now_playing)?.title
      : undefined,
  );
  return (
    <p className="visually-hidden" role="status">
      {playing ? `Now playing: ${playing}` : null}
    </p>
  );
}
