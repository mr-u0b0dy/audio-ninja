import { useState } from 'react';

import type { Schemas } from '../../api';
import { href } from '../../shell/router';
import { AlbumRows } from './Names';
import { AddButton, Row } from './Row';
import { TrackRow } from './TrackRow';
import { describeTrack } from './files';
import type { LibraryActions } from './libraryActions';
import { LIBRARY_STEP, hasOnlyUploads } from './libraryRows';

/** What is in a folder, an album or an artist, or the folders of the library. */
export function Folder({
  listing,
  actions,
  onOpen,
}: {
  listing: Schemas['LibraryListing'];
  actions: LibraryActions;
  onOpen: (path: string) => void;
}) {
  const [shown, setShown] = useState(LIBRARY_STEP);
  const { path, name, folders, albums, tracks, truncated } = listing;
  const { live, play, add, to } = actions;
  const above = folders.length + albums.length;
  const count = above + tracks.length;

  if (count === 0) {
    return path ? <p className="sources__hint">Nothing to play in this folder.</p> : <NoFolders />;
  }
  return (
    <>
      {path ? (
        <div className="sources__inline">
          <button
            type="button"
            className="button"
            aria-label={`Play all in ${name}`}
            disabled={!live}
            onClick={() => {
              play(path, name);
            }}
          >
            Play all
          </button>
          <AddButton title={name} to={to} disabled={!live} onAdd={() => add(path, name)} />
        </div>
      ) : null}
      <ul className="source-list">
        {folders.slice(0, shown).map((folder) => (
          <li key={folder.path} className="source-row">
            <Row
              title={folder.name}
              detail={folder.available ? 'Folder' : 'Not available now'}
              icon="folder"
              press={{
                label: `Open ${folder.name}`,
                disabled: !live || !folder.available,
                onPress: () => {
                  onOpen(folder.path);
                },
              }}
            />
          </li>
        ))}
        {/* An artist has albums and no folders. */}
        <AlbumRows albums={albums.slice(0, shown)} live={live} onOpen={onOpen} />
        {tracks.slice(0, Math.max(0, shown - above)).map((track) => (
          <TrackRow
            key={track.path}
            track={track}
            detail={describeTrack(track)}
            actions={actions}
          />
        ))}
      </ul>
      {hasOnlyUploads(listing) ? <NoFolders /> : null}
      {count > shown ? (
        <button
          type="button"
          className="button"
          onClick={() => {
            setShown(shown + LIBRARY_STEP);
          }}
        >
          Show more, {count - shown} left
        </button>
      ) : truncated ? (
        <p className="sources__hint">This folder holds more than can be shown here.</p>
      ) : null}
    </>
  );
}

function NoFolders() {
  return (
    <p className="sources__hint">
      No music folders yet. <a href={href('settings', 'library')}>Add one in Settings</a>.
    </p>
  );
}
