import { useId, useRef, useState } from 'react';

import type { Schemas } from '../../api';
import type { LayoutDraft } from '../../room/layoutDraft';

/** These two show at once; the standards' long lists open on a press. */
const ALWAYS_OPEN: readonly string[] = ['small-rooms', 'home-theatre'];

/** No saved layout has this id: they are made of letters, digits and hyphens. */
export const UNSAVED = '(unsaved)';

/** The saved layouts, and the presets to start another from. */
export function LayoutPicker({
  saved,
  unsaved,
  presets,
  openId,
  draft,
  disabled,
  onOpen,
  onUnsaved,
  onPreset,
  onImport,
}: {
  saved: Schemas['SavedLayoutList'] | undefined;
  /** The layout in use, when it isn't saved. */
  unsaved: Schemas['SpeakerLayout'] | null;
  presets: Schemas['LayoutPresetList'] | undefined;
  /** Of the layout shown: null for a preset, `UNSAVED` for the unsaved one in use. */
  openId: string | null;
  draft: LayoutDraft | undefined;
  disabled: boolean;
  onOpen: (id: string, name: string) => void;
  onUnsaved: () => void;
  onPreset: (preset: Schemas['LayoutPreset']) => void;
  onImport: (file: File) => void;
}) {
  const id = useId();
  const [search, setSearch] = useState('');
  const file = useRef<HTMLInputElement>(null);
  const wanted = search.trim().toLowerCase();

  const groups = (presets?.groups ?? [])
    .map((group) => ({
      ...group,
      presets: (presets?.presets ?? []).filter(
        (p) =>
          p.groups.includes(group.id) &&
          [p.id, p.name, group.name, ...p.aliases].some((t) => t.toLowerCase().includes(wanted)),
      ),
    }))
    .filter((group) => group.presets.length > 0);

  const chips = (list: Schemas['LayoutPreset'][]) => (
    <ul className="editor-presets">
      {list.map((preset) => (
        <li key={preset.id}>
          <button
            type="button"
            className="button button--small"
            aria-pressed={draft?.based_on === preset.id}
            disabled={disabled}
            onClick={() => {
              onPreset(preset);
            }}
          >
            {preset.name}
          </button>
        </li>
      ))}
    </ul>
  );

  const item = (key: string, name: string, detail: string, open: () => void) => (
    <li key={key}>
      <button
        type="button"
        className="editor-layouts__item"
        aria-current={key === openId}
        disabled={disabled}
        onClick={open}
      >
        <span className="editor-layouts__name">{name}</span>
        <span className="editor-layouts__detail">{detail}</span>
      </button>
    </li>
  );

  return (
    <aside className="editor__side" aria-label="Layouts">
      <h2>Your layouts</h2>
      {unsaved || saved?.layouts.length ? (
        <ul className="editor-layouts">
          {unsaved
            ? item(
                UNSAVED,
                unsaved.name,
                `${count(unsaved.speakers.length)} · in use, not saved`,
                onUnsaved,
              )
            : null}
          {saved?.layouts.map((layout) =>
            item(layout.id, layout.name, describe(layout, presets), () => {
              onOpen(layout.id, layout.name);
            }),
          )}
        </ul>
      ) : saved ? (
        <p className="room-hint">None saved yet.</p>
      ) : null}
      <button
        type="button"
        className="button"
        disabled={disabled}
        onClick={() => file.current?.click()}
      >
        Import a file
      </button>
      <input
        ref={file}
        type="file"
        accept=".json,application/json"
        hidden
        aria-label="Layout file"
        onChange={(event) => {
          const [chosen] = event.target.files ?? [];
          // The same file chosen again is a change again.
          event.target.value = '';
          if (chosen) onImport(chosen);
        }}
      />

      <h2>Start from a preset</h2>
      <label className="visually-hidden" htmlFor={`${id}-search`}>
        Search presets
      </label>
      <input
        id={`${id}-search`}
        type="search"
        className="editor-search"
        placeholder="Search, e.g. 5.1.4 or 22.2"
        value={search}
        onChange={(event) => {
          setSearch(event.target.value);
        }}
      />
      {groups.map((group) =>
        ALWAYS_OPEN.includes(group.id) || wanted ? (
          <section key={group.id} aria-label={group.name}>
            <h3>{group.name}</h3>
            {chips(group.presets)}
          </section>
        ) : (
          <details key={group.id}>
            <summary>{group.name}</summary>
            {chips(group.presets)}
          </details>
        ),
      )}
      {presets && groups.length === 0 ? (
        <p className="room-hint">No preset is called that.</p>
      ) : null}
    </aside>
  );
}

const count = (speakers: number) => `${speakers} speaker${speakers === 1 ? '' : 's'}`;

/** "From 7.2.4 · 13 speakers · in use". */
function describe(
  { based_on, speaker_count, active }: Schemas['SavedLayoutList']['layouts'][number],
  presets: Schemas['LayoutPresetList'] | undefined,
): string {
  const preset = presets?.presets.find(
    (p) => p.id === based_on || p.aliases.includes(based_on ?? ''),
  );
  return [
    based_on ? `From ${preset?.name ?? based_on}` : 'Custom',
    count(speaker_count),
    ...(active ? ['in use'] : []),
  ].join(' · ');
}
