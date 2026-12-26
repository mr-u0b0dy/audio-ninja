import type { Processing } from '../../sound/settings';

/** What every part of the Sound view gets. */
export interface SoundControls {
  settings: Processing;
  change: (part: Partial<Processing>) => void;
  /** The daemon is away. */
  disabled: boolean;
  onProblem: (problem: string | null) => void;
}
