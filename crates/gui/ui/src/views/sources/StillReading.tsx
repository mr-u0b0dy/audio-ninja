import type { Schemas } from '../../api';
import { countItems } from './playlistNames';

/** Says that there can be more in a moment. */
export function StillReading({ index }: { index: Schemas['LibraryIndex'] }) {
  return index.scanning ? (
    <p className="sources__hint">
      Still looking through your music: {countItems(index.tracks)} so far.
    </p>
  ) : null;
}
