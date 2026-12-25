import { useDaemonState } from '../../api';
import type { ApiClient, DaemonState } from '../../api';
import { useRead } from './useRead';

const read = (api: ApiClient) => api.get('/layouts');
/** The setup file lists them too, so its change says when to read again. */
const saved = (s: DaemonState) => s.config?.stored?.config?.saved_layouts;
const active = (s: DaemonState) => s.speakers?.active_layout;

/** The saved layouts and which is in use. */
export function useSavedLayouts() {
  return useRead(read, [useDaemonState(saved), useDaemonState(active)]);
}
