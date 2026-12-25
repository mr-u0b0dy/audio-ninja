import type { ConnectionStatus } from '../api';

export type Tone = 'ok' | 'waiting' | 'problem';

/** The connection in a word or two, for beside the daemon's name. */
export function connectionWords(connection: ConnectionStatus): { tone: Tone; words: string } {
  switch (connection.phase) {
    case 'live':
      return { tone: 'ok', words: 'Connected' };
    case 'retrying':
      return { tone: 'problem', words: 'Not connected' };
    case 'unauthorized':
      return { tone: 'problem', words: 'Needs its code' };
    default:
      return { tone: 'waiting', words: 'Connecting' };
  }
}
