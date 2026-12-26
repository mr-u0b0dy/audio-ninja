import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { ApiClient } from '../../api';
import { NumberField } from '../room/NumberField';
import { useAction } from '../room/useAction';
import { useRead } from '../room/useRead';
import { formatNumber } from '../room/words';
import { Section, Switch } from './parts';

const readLibrary = (api: ApiClient) => api.get('/library/folders');
interface UploadChange {
  enabled?: boolean;
  keep_days?: number;
  max_file_mb?: number;
  max_total_mb?: number;
}
const KEEP_DAYS = [7, 30, 90, 0];

/** The music folders of the daemon's computer, and what becomes of uploads (D7). */
export function LibrarySection() {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const stored = useDaemonState((s) => s.config?.stored?.config?.library);
  const { data, problem, reload } = useRead(readLibrary, stored);
  const action = useAction();
  const [path, setPath] = useState('');
  const id = useId();
  const enabled = live && !action.busy;

  /** With `--no-config` no event tells of the change, so read it after each. */
  const change = (what: string, call: () => Promise<unknown>) =>
    action.run(what, async () => {
      await call();
      await reload();
    });

  function add(event: SubmitEvent) {
    event.preventDefault();
    const wanted = path.trim();
    if (!wanted) return;
    void change('add the folder', () =>
      store.api.post('/library/folders', { body: { path: wanted } }),
    ).then((worked) => {
      if (worked) setPath('');
    });
  }

  if (!data) {
    return problem ? (
      <Section name="library" title="Music library">
        <p>The music folders can’t be read: {problem.message}.</p>
        <button type="button" className="button" onClick={() => void reload()}>
          Try again
        </button>
      </Section>
    ) : null;
  }

  const { folders, uploads, index } = data;
  const setUploads = (body: UploadChange) =>
    void change('change the uploads', () => store.api.post('/library/uploads', { body }));
  const days = KEEP_DAYS.includes(uploads.keep_days)
    ? KEEP_DAYS
    : [uploads.keep_days, ...KEEP_DAYS];

  return (
    <Section name="library" title="Music library" action={action}>
      {folders.length ? (
        <ul className="settings__rows settings__list" aria-label="Music folders">
          {folders.map((folder) => (
            <li key={folder.id}>
              <span className="settings-switch__text">
                <span className="settings__name">{folder.name}</span>
                <span className="settings__hint">
                  {folder.path}
                  {folder.available ? null : (
                    <span className="settings__problem">
                      {' · '}
                      {folder.error ?? 'Not found now'}
                    </span>
                  )}
                </span>
              </span>
              <button
                type="button"
                className="button"
                aria-label={`Remove ${folder.name}`}
                disabled={!enabled}
                onClick={() =>
                  void change('remove the folder', () =>
                    store.api.delete('/library/folders/{id}', { path: { id: folder.id } }),
                  )
                }
              >
                Remove
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p>No folders yet. Add one to browse its music from any device.</p>
      )}
      {folders.length ? (
        <p className="settings__hint">
          {index.scanning ? 'Reading the tags of ' : 'Tags read of '}
          {index.tracks} {index.tracks === 1 ? 'track' : 'tracks'}. Removing a folder here deletes
          no files.
        </p>
      ) : null}
      <form className="settings__add" onSubmit={add}>
        <div className="settings__field">
          <label htmlFor={`${id}-path`}>Folder on the daemon’s computer</label>
          <input
            id={`${id}-path`}
            value={path}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="~/Music"
            onChange={(event) => {
              setPath(event.target.value);
            }}
          />
        </div>
        <button type="submit" className="button" disabled={!enabled || !path.trim()}>
          Add folder
        </button>
      </form>

      <Switch
        label="Take files sent from other devices"
        detail={
          uploads.enabled && !uploads.available ? (
            <span className="settings__problem">{uploads.error ?? 'Not possible now'}</span>
          ) : (
            `${uploads.files} kept now, ${size(uploads.used_bytes / 1e6)}`
          )
        }
        checked={uploads.enabled}
        disabled={!enabled}
        onChange={(on) => {
          setUploads({ enabled: on });
        }}
      />
      {uploads.enabled ? (
        <>
          <div className="settings__field">
            <label htmlFor={`${id}-keep`}>Delete sent files</label>
            <select
              id={`${id}-keep`}
              value={uploads.keep_days}
              disabled={!enabled}
              aria-describedby={`${id}-keep-hint`}
              onChange={(event) => {
                setUploads({ keep_days: Number(event.target.value) });
              }}
            >
              {days.map((n) => (
                <option key={n} value={n}>
                  {n === 0 ? 'Only when space runs out' : `After ${n} ${n === 1 ? 'day' : 'days'}`}
                </option>
              ))}
            </select>
            <p id={`${id}-keep-hint`} className="settings__hint">
              When they need more space than below, the oldest go first. Files in the queue stay.
            </p>
          </div>
          <fieldset className="settings__limits" disabled={!enabled}>
            <legend className="visually-hidden">Limits for sent files</legend>
            <NumberField
              label="Largest file"
              value={uploads.max_file_mb}
              unit=" MB"
              min={1}
              max={uploads.max_total_mb}
              step={100}
              onChange={(max_file_mb) => {
                setUploads({ max_file_mb });
              }}
            />
            <NumberField
              label="All together"
              value={uploads.max_total_mb}
              unit=" MB"
              min={uploads.max_file_mb}
              max={10_000_000}
              step={1000}
              onChange={(max_total_mb) => {
                setUploads({ max_total_mb });
              }}
            />
          </fieldset>
        </>
      ) : null}
    </Section>
  );
}

/** "500 MB", "1.2 GB". */
function size(megabytes: number): string {
  if (megabytes < 1000) return `${formatNumber(Math.ceil(megabytes), 0)} MB`;
  const gigabytes = megabytes / 1000;
  return `${formatNumber(gigabytes, Number.isInteger(gigabytes) ? 0 : 1)} GB`;
}
