import { useId, useRef, useState } from 'react';

import { ApiError, useDaemonState, useDaemonStore } from '../../api';
import { describeEars, earsLabel } from '../../sound/settings';
import type { SoundControls } from './controls';

/** What the daemon takes (`MAX_SOFA_MB`). */
const MAX_MB = 64;
/** A large file on a small computer. */
const TIMEOUT_MS = 120_000;

/**
 * Whose ears headphones play for: also those on network speakers and phones, so it shows when
 * Headphones mode is off too.
 */
export function EarsField({ settings, change, disabled, onProblem }: SoundControls) {
  const id = useId();
  const store = useDaemonStore();
  const ears = useDaemonState((s) => s.config?.ears);
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  // A daemon from before measured ears.
  if (!ears) return null;

  async function load(file: File) {
    onProblem(null);
    setBusy(true);
    try {
      if (file.size > MAX_MB * 1024 * 1024) {
        throw new ApiError('http', `it is larger than ${String(MAX_MB)} MB`);
      }
      await store.api.post('/processing/ears', {
        query: { name: file.name },
        body: file,
        timeoutMs: TIMEOUT_MS,
      });
    } catch (error) {
      const why = error instanceof ApiError ? error.message : 'something went wrong';
      onProblem(`Couldn't use ${file.name}: ${why}`);
    }
    setBusy(false);
  }

  return (
    <>
      <div className="sound-field">
        <label htmlFor={id}>Ears for headphones</label>
        <select
          id={id}
          value={settings.ears}
          disabled={disabled || busy}
          onChange={(event) => {
            change({ ears: event.target.value as typeof settings.ears });
          }}
        >
          <option value="measured">{earsLabel('measured', ears)}</option>
          {ears.own ? <option value="own">{earsLabel('own', ears)}</option> : null}
          <option value="model">{earsLabel('model', ears)}</option>
        </select>
      </div>
      <p className="sound-hint">{describeEars(settings.ears, ears)}</p>
      <button
        type="button"
        className="button"
        disabled={disabled || busy}
        onClick={() => input.current?.click()}
      >
        {busy ? 'Reading the file…' : 'Load your own ears'}
      </button>
      <input
        ref={input}
        type="file"
        hidden
        aria-label="SOFA file"
        // No `accept`: Android's file picker would hide a type it doesn't know.
        onChange={(event) => {
          const [chosen] = event.target.files ?? [];
          // The same file chosen again is a change again.
          event.target.value = '';
          if (chosen) void load(chosen);
        }}
      />
    </>
  );
}
