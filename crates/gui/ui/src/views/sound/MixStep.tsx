import { useId, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../../api';
import { mixName } from '../../sound/settings';
import { formatNumber } from '../room/words';

/** Which of an IAMF file's mixes plays. The daemon takes it with the file, so it is loaded again. */
export function MixStep({
  disabled,
  onProblem,
}: {
  disabled: boolean;
  onProblem: (problem: string | null) => void;
}) {
  const id = useId();
  const store = useDaemonStore();
  const file = useDaemonState((s) => s.transport?.file ?? null);
  const iamf = useDaemonState((s) => s.transport?.iamf ?? null);
  const queued = useDaemonState((s) => {
    const { items = [], current_index: index = null } = s.queue ?? {};
    return index !== null && index < items.length - 1;
  });
  const [busy, setBusy] = useState(false);
  const mixes = iamf?.mix_presentations ?? [];

  async function choose(mix: number) {
    if (file === null) return;
    const { transport, position } = store.getState();
    const playing = transport?.transport_state === 'Playing';
    onProblem(null);
    setBusy(true);
    try {
      await store.api.post('/transport/load-file', {
        body: { file_path: file, mix_presentation_id: mix },
      });
      if (position?.position) {
        await store.api.post('/transport/seek', { body: { position: position.position } });
      }
      if (playing) await store.api.post('/transport/play');
    } catch (error) {
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      onProblem(`Couldn't change the mix: ${why}`);
    }
    setBusy(false);
  }

  return (
    <>
      {mixes.length > 0 ? (
        <div className="sound-field">
          <label htmlFor={id}>IAMF mix</label>
          <select
            id={id}
            value={iamf?.mix_presentation_id ?? ''}
            disabled={disabled || busy || mixes.length < 2}
            onChange={(event) => void choose(Number(event.target.value))}
          >
            {iamf?.mix_presentation_id == null ? <option value="">—</option> : null}
            {mixes.map((mix) => (
              <option key={mix.id} value={mix.id}>
                {mixName(mix, navigator.language)}
              </option>
            ))}
          </select>
        </div>
      ) : null}
      <p className="sound-hint">
        {mixes.length > 0
          ? iamf?.loudness_lkfs == null
            ? null
            : `The file gives its loudness as ${formatNumber(iamf.loudness_lkfs, 1)} LUFS. `
          : file === null
            ? null
            : 'This file has one mix. '}
        {mixes.length > 1 && queued
          ? 'After a change the queue waits: press Next to go on with it.'
          : 'Some IAMF files carry more than one mix, such as a dialogue-forward one.'}
      </p>
    </>
  );
}
