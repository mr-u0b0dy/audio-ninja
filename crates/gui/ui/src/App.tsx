import { useDaemonState } from './api';
import { Connect } from './daemons/Connect';
import { Shell } from './shell/Shell';
import { useRoute } from './shell/router';

/** The pairing screen while the daemon wants its code or someone adds one; else the shell. */
export function App() {
  const locked = useDaemonState((s) => s.connection.phase === 'unauthorized');
  const { view, rest } = useRoute();
  if (locked || view === 'connect') return <Connect />;
  return <Shell route={{ view, rest }} />;
}
