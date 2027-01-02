import type { Schemas } from '../../api';
import { AddButton, Row } from './Row';
import type { LibraryActions } from './libraryActions';

/** A track of the library: press it to play it now, + to add it. */
export function TrackRow({
  track,
  detail,
  actions: { live, play, add, to },
}: {
  track: Schemas['LibraryTrack'];
  detail: string;
  actions: LibraryActions;
}) {
  const off = !live || track.status === 'unreadable';
  return (
    <li className="source-row">
      <Row
        title={track.title}
        detail={detail}
        press={{
          label: `Play ${track.title}`,
          disabled: off,
          onPress: () => {
            play(track.path, track.title);
          },
        }}
      />
      <AddButton
        title={track.title}
        to={to}
        disabled={off}
        onAdd={() => add(track.path, track.title)}
      />
    </li>
  );
}
