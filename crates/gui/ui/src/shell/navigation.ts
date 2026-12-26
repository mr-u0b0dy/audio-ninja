import type { IconName } from '../components/Icon';
import type { ViewId } from './router';

/** Every view that opens inside the shell; the pairing screen and the first setup replace it. */
export type ShellViewId = Exclude<ViewId, 'connect' | 'first-run'>;

export const ENTRIES: Record<ShellViewId, { label: string; icon: IconName }> = {
  'now-playing': { label: 'Now playing', icon: 'play' },
  sources: { label: 'Sources', icon: 'sources' },
  room: { label: 'Room', icon: 'room' },
  sound: { label: 'Sound', icon: 'sound' },
  calibrate: { label: 'Calibrate', icon: 'calibrate' },
  health: { label: 'Health', icon: 'health' },
  settings: { label: 'Settings', icon: 'settings' },
  more: { label: 'More', icon: 'more' },
};

/** The rail from the top; Settings sits apart at its bottom. */
export const RAIL = ['now-playing', 'sources', 'room', 'sound', 'calibrate', 'health'] as const;

/** The phone's tabs, and what More holds. */
export const TABS = ['now-playing', 'sources', 'room', 'more'] as const;
export const IN_MORE = ['sound', 'calibrate', 'health', 'settings'] as const;

/** Views under More light up its tab. */
export const tabOf = (view: ShellViewId): ShellViewId =>
  (IN_MORE as readonly ShellViewId[]).includes(view) ? 'more' : view;
