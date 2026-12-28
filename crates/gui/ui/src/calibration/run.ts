/** A calibration run in the words the Calibrate view uses. No React. */
import type { Schemas } from '../api';

export type RunStatus = Schemas['CalibrationStatus'];
export type Result = Schemas['CalibrationResult'];

export const STEPS = ['Microphone', 'Measure each speaker', 'Review', 'Apply or export'] as const;

/** The daemon's own range and defaults (`CalibrationRequest`). */
export const TONE = {
  seconds: { min: 1, max: 10, usual: 3 },
  level: { min: -40, max: -3, usual: -12 },
} as const;
/** Silence after each tone, for the room to die down. */
const TAIL_SECONDS = 1;

/** How long measuring takes: the first speaker plays twice. */
export const runSeconds = (speakers: number, toneSeconds: number): number =>
  (speakers + 1) * (toneSeconds + TAIL_SECONDS);

/** Share of `progress` that is playing; the rest is working out the corrections. */
const PLAYING = 0.9;

export interface Turn {
  /** From 0; the number of speakers when the first one plays again. */
  index: number;
  id: string;
  again: boolean;
}

/** Whose tone plays now. The first speaker plays once more at the end, to check the clocks. */
export function turnOf({ current_speaker: id, speakers, progress }: RunStatus): Turn | null {
  if (id === null) return null;
  const index = speakers.indexOf(id);
  // All tones are as long, so the first and the last never meet at the middle.
  const again = index === 0 && progress > PLAYING / 2;
  return { index: again ? speakers.length : index, id, again };
}

/** All tones have played: it can't be cancelled any more, and noise does no harm. */
export const allPlayed = ({ state, current_speaker, progress }: RunStatus): boolean =>
  state === 'analyzing' || (current_speaker === null && progress > PLAYING - 0.01);

type InputDevice = Schemas['InputDeviceInfo'];

/**
 * The names of the inputs that can record. The daemon lists each as "Name (type)", and finds one
 * by its bare name. The loopback and the monitors hear what the computer plays, not the room.
 */
export function microphones(devices: readonly Pick<InputDevice, 'id' | 'device_type'>[]): string[] {
  const names = devices
    .filter((d) => !/\((loopback|monitor)\)$/.test(d.id))
    .map((d) => d.id.replace(/ \([^()]*\)$/, ''));
  return [...new Set(names)];
}

/** What went wrong, with the names of the speakers and as a sentence. */
export function sentence(
  text: string,
  speakers: readonly Pick<Schemas['LayoutSpeaker'], 'id' | 'name'>[],
): string {
  const named = text.replace(/\bspeaker (\S+)/, (whole, id: string) => {
    return speakers.find((s) => s.id === id)?.name ?? whole;
  });
  return `${named.charAt(0).toUpperCase()}${named.slice(1)}${/[.?!]$/.test(named) ? '' : '.'}`;
}

/** The result is for speakers that are no longer there. */
export const isStale = (results: readonly Result[], layoutSpeakers: readonly string[]): boolean =>
  results.some((r) => !layoutSpeakers.includes(r.speaker_id));
