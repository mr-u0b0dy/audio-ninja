import { useEffect, useState } from 'react';

import { useDaemonStore } from '../api';

/**
 * The cover of what is playing. Without a picture that can be shown there is nothing: no
 * stand-in, and the title takes the room. It says nothing to screen readers: the title is
 * right beside it.
 */
export function Cover({ artwork, size }: { artwork: string | undefined; size: 'large' | 'mini' }) {
  const url = usePicture(artwork);
  const [broken, setBroken] = useState<string | null>(null);
  if (!artwork || url === null || broken === artwork) return null;
  return (
    <span className={`cover cover--${size}`}>
      {url ? (
        <img
          src={url}
          alt=""
          onError={() => {
            setBroken(artwork);
          }}
        />
      ) : null}
    </span>
  );
}

/**
 * An address for the picture, `undefined` until it is here and `null` when it can't be had.
 * An `<img>` can't send the daemon's code, so it is fetched like everything else.
 */
function usePicture(id: string | undefined): string | null | undefined {
  const { api } = useDaemonStore();
  const [picture, setPicture] = useState<{ id: string; url: string | null }>();
  useEffect(() => {
    if (!id) return;
    const abort = new AbortController();
    let url: string | null = null;
    api
      .getBlob('/now-playing/artwork', { query: { id }, signal: abort.signal })
      .then((blob) => {
        if (abort.signal.aborted) return;
        url = URL.createObjectURL(blob);
        setPicture({ id, url });
      })
      .catch(() => {
        if (!abort.signal.aborted) setPicture({ id, url: null });
      });
    return () => {
      abort.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [api, id]);
  return picture && picture.id === id ? picture.url : undefined;
}
