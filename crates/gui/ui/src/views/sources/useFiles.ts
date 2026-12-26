import { useEffect, useState } from 'react';
import type { DragEvent } from 'react';

import { useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { isThisComputer } from '../../daemons/known';
import { followDrops, isDesktopApp, pickFile } from './desktop';
import { isAudioFile, nameOfPath, whyNoUploads } from './files';
import { addToQueue, playNow } from './play';
import type { Uploader } from './uploads';
import type { Action } from '../room/useAction';
import { useRead } from '../room/useRead';

const readSettings = (api: ApiClient) => api.get('/library/folders');

/**
 * Files of the device in someone's hands. They are sent to the daemon, except in the desktop app on
 * the daemon's own computer: there the daemon can read them where they are.
 */
export function useFiles(act: Action, uploader: Uploader) {
  const store = useDaemonStore();
  const { data: settings } = useRead(readSettings);
  const [over, setOver] = useState(false);

  const inPlace = isDesktopApp() && isThisComputer(store.daemon.address);
  /** Why no file can be opened, or null. Until the daemon has said, trying is fine. */
  const refused = inPlace || !settings ? null : whyNoUploads(settings.uploads);
  /** The desktop app's window gives paths, which another computer can't read. */
  const canDrop = refused === null && (inPlace || !isDesktopApp());
  const extensions = settings?.uploads.extensions;
  const { run, fail } = act;

  useEffect(() => {
    if (!isDesktopApp()) return;
    return followDrops(
      (held) => {
        setOver(held && inPlace);
      },
      (paths) => {
        if (!inPlace) {
          fail('To send files to another computer, use Open file.');
          return;
        }
        const audio = paths.filter((path) => !extensions || isAudioFile(path, extensions));
        void (async () => {
          for (const file of audio) {
            const added = await run(`add ${nameOfPath(file)}`, () => addToQueue(store, { file }));
            if (!added) return;
          }
          if (audio.length < paths.length) {
            fail('Some of that isn’t a file type Audio Ninja plays.');
          }
        })();
      },
    );
  }, [store, inPlace, extensions, run, fail]);

  /** With the system's own dialog. The page's file input does it otherwise. */
  const openInPlace = () =>
    run('open that file', async () => {
      const file = await pickFile();
      if (file !== null) await playNow(store, { file });
    });

  const carriesFiles = (event: DragEvent) => event.dataTransfer.types.includes('Files');
  /** For the element that takes drops. In the desktop app they come another way. */
  const dropTarget = {
    onDragOver: (event: DragEvent) => {
      if (!carriesFiles(event)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = canDrop ? 'copy' : 'none';
      setOver(canDrop);
    },
    onDragLeave: (event: DragEvent) => {
      // Also sent when the pointer goes from one part of the page to another.
      if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOver(false);
    },
    onDrop: (event: DragEvent) => {
      if (!carriesFiles(event)) return;
      // Otherwise the browser leaves the app to show the file.
      event.preventDefault();
      setOver(false);
      if (canDrop) uploader.add(event.dataTransfer.files, { play: false });
    },
  };

  return { inPlace, refused, canDrop, extensions, over, openInPlace, dropTarget };
}
