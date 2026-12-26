import { useCallback, useEffect, useState } from 'react';

import { useDaemonState, useDaemonStore } from '../../api';
import type { DaemonStore, Schemas } from '../../api';
import { problemOf, sameLayout, toRequest } from '../../room/layoutDraft';
import type { LayoutDraft } from '../../room/layoutDraft';
import { downloadJson } from './download';
import { useAction } from './useAction';
import type { Action } from './useAction';
import { useSavedLayouts } from './useSavedLayouts';
import { listNames } from './words';

/** What the editor shows when it isn't simply the layout in use. */
interface Opened {
  /** Null until it is saved. */
  savedId: string | null;
  /** The unsaved layout in use: saving it puts the saved one in use. */
  playsNow: boolean;
  /** As it was opened, to tell whether anything changed. */
  base: LayoutDraft;
  draft: LayoutDraft;
}

export interface LayoutEditor {
  /** Undefined while loading. */
  draft: LayoutDraft | undefined;
  savedId: string | null;
  /** Speakers that were there when it was opened. The wiring goes by their ids. */
  baseIds: ReadonlySet<string>;
  dirty: boolean;
  /** It is what the daemon plays on. */
  inUse: boolean;
  saved: Schemas['SavedLayoutList'] | undefined;
  /** What the last save or import did. */
  notice: string | null;
  action: Action;
  change: (draft: LayoutDraft) => void;
  /** Back to how it was opened. */
  discard: () => void;
  openSaved: (id: string) => Promise<void>;
  /** The layout in use, when it isn't one of the saved ones. */
  unsaved: Schemas['SpeakerLayout'] | null;
  openUnsaved: () => void;
  openPreset: (preset: Schemas['LayoutPreset']) => void;
  save: () => Promise<void>;
  use: () => Promise<void>;
  remove: () => Promise<void>;
  importFile: (file: Blob) => Promise<void>;
  exportFile: () => Promise<void>;
}

/** Unsaved changes outlive the view, so that a look at another one doesn't lose them. */
const kept = new WeakMap<DaemonStore, { address: string; opened: Opened }>();

const NOTHING: LayoutDraft = { name: '', speakers: [] };

export function useLayoutEditor(): LayoutEditor {
  const store = useDaemonStore();
  const current = useDaemonState((s) => s.layout);
  const active = useDaemonState((s) => s.speakers?.active_layout ?? null);
  const savedLayouts = useSavedLayouts();
  const action = useAction();
  const { run, fail, dismiss } = action;
  const { address } = store.daemon;
  const [notice, setNotice] = useState<string | null>(null);
  const [opened, setOpened] = useState<Opened | null>(() => {
    const last = kept.get(store);
    return last?.address === address ? last.opened : null;
  });

  useEffect(() => {
    if (opened) kept.set(store, { address, opened });
    else kept.delete(store);
  }, [store, address, opened]);

  const changed = opened !== null && !sameLayout(opened.base, opened.draft);
  /** An unsaved one was in use when it was opened, and is as long as no saved one is. */
  const isInUse = ({ savedId, playsNow }: Opened) =>
    savedId === null ? playsNow && active === null : savedId === active;
  // Untouched, the layout in use follows the daemon: something else may change it too.
  const follows = opened === null || (!changed && (opened.playsNow || isInUse(opened)));
  const shown: Opened | null = !follows
    ? opened
    : current === undefined
      ? null
      : {
          savedId: active,
          playsNow: true,
          base: current ?? NOTHING,
          draft: current ?? NOTHING,
        };

  const show = useCallback((layout: Schemas['SavedLayout'], text: string | null = null) => {
    setOpened({ savedId: layout.id, playsNow: false, base: layout, draft: layout });
    setNotice(text);
  }, []);

  /** After the layout in use may have changed: the daemon tells only what it stored. */
  const { reload } = savedLayouts;
  const reread = useCallback(
    () => Promise.all([store.refresh('layout'), reload()]),
    [store, reload],
  );

  const openSaved = useCallback(
    async (id: string) => {
      setNotice(null);
      await run('open the layout', async () => {
        show(await store.api.get('/layouts/{id}', { path: { id } }));
      });
    },
    [run, show, store],
  );

  const openPreset = useCallback(
    ({ id, name, speakers }: Schemas['LayoutPreset']) => {
      dismiss();
      setNotice(null);
      const draft = { name, based_on: id, speakers };
      setOpened({ savedId: null, playsNow: false, base: draft, draft });
    },
    [dismiss],
  );

  async function save() {
    if (!shown) return;
    const { draft, savedId } = shown;
    const wasInUse = isInUse(shown);
    const problem = problemOf(draft);
    if (problem) {
      fail(problem);
      return;
    }
    setNotice(null);
    let answer: Schemas['SavedLayout'] | undefined;
    await run('save the layout', async () => {
      const body = toRequest(draft);
      answer = savedId
        ? await store.api.put('/layouts/{id}', { path: { id: savedId }, body })
        : await store.api.post('/layouts', { body });
    });
    if (!answer) return;
    show(answer, answer.active ? describeUse('Saved', answer) : 'Saved.');
    if (savedId === null && wasInUse) await put(answer.id, 'Saved');
    else await reread();
  }

  async function put(id: string, done: string) {
    await run('use the layout', async () => {
      const used = await store.api.post('/layouts/{id}/activate', { path: { id } });
      show(used, describeUse(done, used));
    });
    await reread();
  }

  async function use() {
    if (shown?.savedId) await put(shown.savedId, 'In use now');
  }

  async function remove() {
    const id = shown?.savedId;
    if (!id) return;
    setNotice(null);
    const worked = await run('delete the layout', () =>
      store.api.delete('/layouts/{id}', { path: { id } }),
    );
    if (!worked) return;
    setOpened(null);
    setNotice(`${shown.base.name} is deleted.`);
    await reread();
  }

  async function importFile(file: Blob) {
    setNotice(null);
    let body: Schemas['LayoutFile'];
    try {
      body = JSON.parse(await file.text()) as Schemas['LayoutFile'];
    } catch {
      fail("That isn't a layout file. Choose one that was exported from Audio Ninja.");
      return;
    }
    await run('import the layout', async () => {
      show(await store.api.post('/layouts/import', { body }), 'Imported and saved.');
    });
    await reload();
  }

  async function exportFile() {
    const id = shown?.savedId;
    if (!id || changed) {
      fail('Save the layout first, then export it.');
      return;
    }
    await run('export the layout', async () => {
      const name = `${id}.layout.json`;
      downloadJson(name, await store.api.get('/layouts/{id}/export', { path: { id } }));
      setNotice(`Exported as ${name}.`);
    });
  }

  return {
    draft: shown?.draft,
    savedId: shown?.savedId ?? null,
    baseIds: new Set(shown?.base.speakers.map((s) => s.id)),
    dirty: changed,
    inUse: shown !== null && isInUse(shown),
    saved: savedLayouts.data,
    notice,
    action,
    change: (draft) => {
      if (!shown) return;
      setNotice(null);
      setOpened({ ...shown, draft });
    },
    discard: () => {
      setNotice(null);
      setOpened(!shown || shown.playsNow ? null : { ...shown, draft: shown.base });
    },
    openSaved,
    unsaved: active === null && current?.speakers.length ? current : null,
    openUnsaved: () => {
      dismiss();
      setNotice(null);
      setOpened(null);
    },
    openPreset,
    save,
    use,
    remove,
    importFile,
    exportFile,
  };
}

function describeUse(
  done: string,
  { speakers, needs_wiring = [] }: Schemas['SavedLayout'],
): string {
  if (needs_wiring.length === 0) return `${done}.`;
  const names = needs_wiring.map((id) => speakers.find((s) => s.id === id)?.name ?? id);
  return `${done}. Not wired yet: ${listNames(names)}.`;
}
