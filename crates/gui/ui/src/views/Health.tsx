import { HealthView } from './health/HealthView';

/** Whether every output works, how far each is behind, and what the daemon itself uses. */
export function Health() {
  return <HealthView />;
}
