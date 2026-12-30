/** What phones and apps can play to, in words: also the ways this build doesn't have. */
import type { Schemas } from '../../api';

export interface ReceiverRow {
  id: string;
  label: string;
  /** Null when this build doesn't have it. */
  on: boolean | null;
  detail: string;
  tone: 'quiet' | 'live' | 'problem';
}

interface Kind {
  label: string;
  /** The daemon's names for it. */
  ids: readonly string[];
  missing: string;
  /** What to know before looking for it on the phone. */
  hint?: string;
}

const KINDS: readonly Kind[] = [
  // Not a receiver, and no build has one: the guide is `listen/spotify-connect.md` of the docs.
  {
    label: 'Spotify',
    ids: [],
    missing:
      'Plays through Spotify’s own player, on Linux. See “Play Spotify” in the documentation',
  },
  {
    label: 'AirPlay',
    ids: ['airplay'],
    missing: 'AirPlay isn’t in this build',
    hint: 'iPhones, iPads and Macs may not play to it',
  },
  { label: 'UPnP / DLNA', ids: ['dlna'], missing: 'DLNA isn’t in this build' },
  {
    label: 'Music Assistant',
    ids: ['snapcast', 'sendspin'],
    missing: 'Snapcast and Sendspin servers can’t play to this build',
  },
];

export function receiverRows(view: Schemas['ReceiversView']): ReceiverRow[] {
  const known = KINDS.flatMap((kind): ReceiverRow[] => {
    const here = view.receivers.filter((r) => kind.ids.includes(r.id));
    if (here.length > 0) return here.map((r) => rowOf(r, view, kind.hint));
    const { label, missing } = kind;
    return [{ id: label, label, on: null, detail: missing, tone: 'quiet' }];
  });
  const ids = KINDS.flatMap((kind) => kind.ids);
  const others = view.receivers.filter((r) => !ids.includes(r.id));
  return [...known, ...others.map((r) => rowOf(r, view))];
}

function rowOf(receiver: Schemas['Receiver'], view: Schemas['ReceiversView'], hint?: string) {
  return {
    id: receiver.id,
    label: receiver.label,
    on: receiver.enabled,
    ...stateOf(receiver, view, hint),
  };
}

function stateOf(
  { id, state, last_error: error, warning }: Schemas['Receiver'],
  { active }: Schemas['ReceiversView'],
  hint?: string,
): Pick<ReceiverRow, 'detail' | 'tone'> {
  switch (state) {
    case 'off':
      return { detail: 'Off', tone: 'quiet' };
    case 'error':
      return { detail: `Couldn’t start${error ? `: ${error}` : ''}`, tone: 'problem' };
    case 'active': {
      const from = active?.receiver === id ? (active.sender.name ?? active.sender.address) : null;
      return { detail: from ? `Playing now, from ${from}` : 'Playing now', tone: 'live' };
    }
    case 'waiting':
      return warning
        ? { detail: `On, but ${warning}`, tone: 'problem' }
        : { detail: hint ? `Ready. ${hint}` : 'Ready', tone: 'quiet' };
  }
}

/** The line above the list. */
export function whatTheySee({ receivers, policy }: Schemas['ReceiversView']): string {
  const names = [...new Set(receivers.filter((r) => r.enabled).map((r) => `“${r.name}”`))];
  if (names.length === 0) {
    return 'Turn one on, and any phone or app on your network can play to these speakers, without a code.';
  }
  const rule =
    policy === 'last_wins'
      ? 'Whoever starts playing last takes over.'
      : 'Whoever is playing keeps the speakers until they stop.';
  return `These apps see Audio Ninja as ${names.join(' or ')}. ${rule}`;
}
