/** The daemon, for screens: see `store.ts` for how the state stays current. */
export { ApiClient, ApiError } from './client';
export type { Answer, ApiErrorKind, Schemas } from './client';
export {
  LOCAL_DAEMON,
  homeDaemon,
  inBrowser,
  loadConnection,
  parseAddress,
  saveConnection,
} from './connection';
export type { DaemonConnection } from './connection';
export type { ConnectionStatus } from './events';
export { DaemonProvider } from './DaemonProvider';
export { useDaemonState, useDaemonStore, useMeters } from './hooks';
export { DaemonStore } from './store';
export type { DaemonState, ResourceName } from './store';
