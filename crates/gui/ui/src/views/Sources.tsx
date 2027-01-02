import { useEffect, useRef, useSyncExternalStore } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import { ErrorBanner } from '../components/ErrorBanner';
import { View } from '../components/View';
import { phoneApp } from '../phone';
import { useRoute } from '../shell/router';
import { useLayout } from '../shell/useLayout';
import { Capture } from './sources/Capture';
import { Library } from './sources/Library';
import { PhonesAndApps } from './sources/PhonesAndApps';
import { Playlists } from './sources/Playlists';
import { Queue } from './sources/Queue';
import { Radio } from './sources/Radio';
import { Sending } from './sources/Sending';
import { uploaderOf } from './sources/uploads';
import { useAction } from './room/useAction';
import { useFiles } from './sources/useFiles';
import './sources/sources.css';

/**
 * Everything that can play, and the queue. One file per section in `sources/`. `#/sources/queue`
 * opens at the section whose heading has the id `sources-queue`.
 */
export function Sources() {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const act = useAction();
  const uploader = uploaderOf(store);
  const uploads = useSyncExternalStore(uploader.subscribe, uploader.getState);
  const files = useFiles(act, uploader);
  const phone = useLayout() === 'phone';
  const input = useRef<HTMLInputElement>(null);
  const sections = useRef<HTMLDivElement>(null);
  const [section] = useRoute().rest;

  useEffect(() => {
    if (!section) return;
    // Focus scrolls there too, and puts the keyboard and screen readers in the right place.
    sections.current?.querySelector<HTMLElement>(`#sources-${CSS.escape(section)}`)?.focus();
  }, [section]);

  const openFile = (
    <>
      <button
        type="button"
        className="button"
        disabled={!live || files.refused !== null}
        onClick={() => {
          if (files.inPlace) void files.openInPlace();
          else input.current?.click();
        }}
      >
        Open file
      </button>
      <input
        ref={input}
        type="file"
        multiple
        hidden
        aria-label="Files to send"
        // Android's file picker would hide what it has no type for, .iamf among it.
        accept={
          phoneApp()
            ? undefined
            : ['audio/*', ...(files.extensions ?? []).map((e) => `.${e}`)].join(',')
        }
        onChange={(event) => {
          uploader.add(event.target.files ?? [], { play: true });
          // So that picking the same file again counts as a change.
          event.target.value = '';
        }}
      />
    </>
  );

  return (
    <div className={`sources${files.over ? ' sources--over' : ''}`} {...files.dropTarget}>
      {act.problem ? (
        <div className="sources__banner">
          <ErrorBanner onDismiss={act.dismiss}>{act.problem}</ErrorBanner>
        </div>
      ) : null}
      <View title="Sources" actions={openFile}>
        {files.refused ? <p className="sources__hint">{files.refused}</p> : null}
        <Sending items={uploads.items} uploader={uploader} />
        {/* Another daemon has another library, inputs and queue: start over. */}
        <div key={store.daemon.address} ref={sections} className="sources__columns">
          <div className="sources__column sources__column--music">
            <Library act={act} stored={uploads.stored} />
            <Playlists act={act} />
            <Radio act={act} />
          </div>
          <div className="sources__column sources__column--devices">
            <PhonesAndApps act={act} />
            <Capture act={act} />
          </div>
          <Queue act={act} hint={files.canDrop && !phone ? 'Drop files here to add them.' : ''} />
        </div>
      </View>
    </div>
  );
}
