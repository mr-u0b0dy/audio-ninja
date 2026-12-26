import { useEffect, useMemo, useRef, useState } from 'react';

import { useDaemonState } from '../../api';
import type { ApiClient } from '../../api';
import { ErrorBanner } from '../../components/ErrorBanner';
import { RoomPlan } from '../../room/RoomPlan';
import { canDrag } from '../../room/geometry';
import {
  LIMITS,
  addSpeaker,
  changeSpeaker,
  positionsIn,
  removeSpeaker,
  takePosition,
} from '../../room/layoutDraft';
import { href } from '../../shell/router';
import { ConfirmButton } from './ConfirmButton';
import { LayoutPicker, UNSAVED } from './LayoutPicker';
import { SpeakerPanel } from './SpeakerPanel';
import { useLayoutEditor } from './useLayoutEditor';
import { useRead } from './useRead';
import { useWide } from './useWide';
import './room.css';
import './editor.css';

const readPresets = (api: ApiClient) => api.get('/layouts/presets');

/** Another layout, asked for while this one has unsaved changes. */
interface Leaving {
  name: string;
  go: () => void;
}

/** Places speakers, by hand or from a preset, and keeps the result as a saved layout. */
export function LayoutEditor() {
  const wide = useWide();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const editor = useLayoutEditor();
  const { draft, savedId, dirty, inUse, action, notice, change } = editor;
  const presets = useRead(readPresets).data;
  const positions = useMemo(() => positionsIn(presets?.presets ?? []), [presets]);
  const [selected, setSelected] = useState<string | null>(null);
  const [leaving, setLeaving] = useState<Leaving | null>(null);
  const [added, setAdded] = useState(0);
  const nameField = useRef<HTMLInputElement>(null);
  const frame = useRef<HTMLDivElement>(null);

  const speaker = draft?.speakers.find((s) => s.id === selected);
  const idle = live && !action.busy;

  useEffect(() => {
    if (added === 0) return;
    nameField.current?.focus();
    nameField.current?.select();
  }, [added]);

  /** Straight away, or once the changes may go. */
  function leaveFor(name: string, go: () => void) {
    const next = () => {
      setLeaving(null);
      setSelected(null);
      go();
    };
    if (dirty) setLeaving({ name, go: next });
    else next();
  }

  function save() {
    const bad = frame.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    if (bad) bad.focus();
    else void editor.save();
  }

  function add() {
    if (!draft) return;
    const next = addSpeaker(draft);
    change(next.draft);
    setSelected(next.id);
    setAdded(added + 1);
  }

  const state = dirty
    ? 'Changes not saved'
    : savedId === null
      ? 'Not saved'
      : inUse
        ? 'In use'
        : 'Not in use';

  const layouts = (
    <div key="layouts" className="editor__layouts">
      <LayoutPicker
        saved={editor.saved}
        presets={presets}
        unsaved={editor.unsaved}
        openId={savedId ?? (inUse ? UNSAVED : null)}
        draft={draft}
        disabled={!idle}
        onOpen={(id, name) => {
          leaveFor(name, () => void editor.openSaved(id));
        }}
        onUnsaved={() => {
          leaveFor(editor.unsaved?.name ?? '', editor.openUnsaved);
        }}
        onPreset={(preset) => {
          leaveFor(preset.name, () => {
            editor.openPreset(preset);
          });
        }}
        onImport={(file) => {
          leaveFor(file.name, () => void editor.importFile(file));
        }}
      />
    </div>
  );

  const main = (
    <div key="main" className="editor__main">
      {/* Always as tall as with the button: the plan mustn't move when a drag makes it appear. */}
      <div className="editor__top">
        <a className="editor__back" href={href('room')}>
          Back to Room
        </a>
        <p role="status">
          {notice ? `${notice} ` : null}
          {draft ? <span className="room-muted">{state}</span> : null}
        </p>
        {dirty ? (
          <button
            type="button"
            className="button button--small"
            aria-label="Discard changes"
            onClick={editor.discard}
          >
            Discard
          </button>
        ) : null}
      </div>
      <h1 className="visually-hidden">Edit layout</h1>
      {action.problem ? (
        <ErrorBanner onDismiss={action.dismiss}>{action.problem}</ErrorBanner>
      ) : null}
      {leaving ? (
        <ErrorBanner
          actions={
            <>
              <button type="button" className="button button--danger" onClick={leaving.go}>
                Discard them and open {leaving.name}
              </button>
              <button
                type="button"
                className="button"
                onClick={() => {
                  setLeaving(null);
                }}
              >
                Keep editing
              </button>
            </>
          }
        >
          Your changes to {draft?.name || 'this layout'} aren’t saved.
        </ErrorBanner>
      ) : null}
      {draft ? (
        <>
          <header className="editor__header">
            <input
              className="editor__name"
              aria-label="Layout name"
              value={draft.name}
              maxLength={LIMITS.name}
              autoComplete="off"
              onChange={(event) => {
                change({ ...draft, name: event.target.value });
              }}
            />
            <div className="editor__bar">
              <button
                type="button"
                className="button"
                disabled={draft.speakers.length >= LIMITS.speakers}
                onClick={add}
              >
                Add speaker
              </button>
              <button
                type="button"
                className="button"
                disabled={!idle}
                onClick={() => void editor.exportFile()}
              >
                Export
              </button>
              {savedId !== null && !inUse && !dirty ? (
                <button
                  type="button"
                  className="button button--main"
                  disabled={!idle}
                  onClick={() => void editor.use()}
                >
                  Use this layout
                </button>
              ) : (
                <button
                  type="button"
                  className="button button--main"
                  disabled={!idle || (savedId !== null && !dirty)}
                  onClick={save}
                >
                  Save layout
                </button>
              )}
            </div>
          </header>
          {draft.speakers.length ? (
            <RoomPlan
              layout={draft}
              selected={selected}
              tag={speaker && `${speaker.name}${canDrag(speaker) ? ' · drag to move' : ''}`}
              onSelect={setSelected}
              onMove={(id, to) => {
                change(changeSpeaker(draft, id, to));
              }}
            />
          ) : (
            <p className="room-hint">Start from a preset, or add a speaker.</p>
          )}
        </>
      ) : null}
    </div>
  );

  const panel = draft ? (
    <aside key="speaker" className="editor__speaker" aria-label="Selected speaker">
      {speaker ? (
        <SpeakerPanel
          speaker={speaker}
          subwoofers={draft.speakers.filter((s) => s.kind === 'subwoofer')}
          known={(savedId !== null || inUse) && editor.baseIds.has(speaker.id)}
          positions={positions}
          taken={
            new Set(
              draft.speakers.flatMap((s) => (s.id !== speaker.id && s.label ? [s.label] : [])),
            )
          }
          nameField={nameField}
          onChange={(part) => {
            change(changeSpeaker(draft, speaker.id, part));
          }}
          onPosition={(position) => {
            const isNew = !editor.baseIds.has(speaker.id);
            const next = takePosition(draft, speaker, position, positions, isNew);
            change(next.draft);
            setSelected(next.id);
          }}
          onRemove={
            draft.speakers.length > 1
              ? () => {
                  change(removeSpeaker(draft, speaker.id));
                  setSelected(null);
                }
              : undefined
          }
        />
      ) : (
        <>
          {draft.speakers.length ? (
            <p className="room-hint">
              Select a speaker to name it, or to type its angle and distance. Drag one to where it
              really stands.
            </p>
          ) : null}
          {savedId !== null ? (
            <ConfirmButton
              key={savedId}
              question={
                inUse
                  ? 'Delete it from your layouts? The speakers play on as they are.'
                  : 'Delete it from your layouts?'
              }
              confirm="Delete layout"
              disabled={!idle}
              onConfirm={() => void editor.remove()}
            >
              Delete layout
            </ConfirmButton>
          ) : null}
        </>
      )}
    </aside>
  ) : null;

  // The keyboard follows what the eye sees.
  return (
    <div className={wide ? 'editor editor--wide' : 'editor'} ref={frame}>
      {wide ? [layouts, main, panel] : [main, panel, layouts]}
    </div>
  );
}
