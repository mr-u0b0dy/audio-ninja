import { createContext } from 'react';

import type { DaemonStore } from './store';

export const DaemonContext = createContext<DaemonStore | null>(null);
