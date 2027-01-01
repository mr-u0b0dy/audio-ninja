/** A calibration run in the words the Calibrate view uses. No React. */
import type { Schemas } from '../api';

export type RunStatus = Schemas['CalibrationStatus'];
export type Result = Schemas['CalibrationResult'];

export const STEPS = ['Microphone', 'Measure each speaker', 'Review', 'Apply or export'] as const;

/** The daemon's own range and defaults (`CalibrationRequest`). */
export const TONE = {
  seconds: { min: 1, max: 10, usual: 3 },
  level: { min: -40, max: -3, usual: -12 },
  repeats: { min: 1, max: 5, usual: 3 },
} as const;
/** Silence after each tone, for the room to die down. */
const TAIL_SECONDS = 1;
/** Quiet before each speaker, to hear the room alone. */
const NOISE_SECONDS = 2;

/** How long measuring takes: the first speaker plays once more at the end. */
export const runSeconds = (speakers: number, toneSeconds: number, repeats: number): number => {
  const tone = toneSeconds + TAIL_SECONDS;
  return speakers * (NOISE_SECONDS + repeats * tone) + tone;
};

/** "46 seconds", or "3 minutes" when it takes that long. */
export const duration = (seconds: number): string =>
  seconds < 90 ? `${seconds} seconds` : `${Math.round(seconds / 60)} minutes`;

/** The quietest the microphone's meter shows, in dBFS. */
const METER_FLOOR = -90;

/** How far along its meter a level is, from 0 to 1. */
export const meterShare = (db: number): number => Math.min(1, Math.max(0, 1 - db / METER_FLOOR));

/** Share of `progress` that is playing; the rest is working out the corrections. */
const PLAYING = 0.9;

export interface Turn {
  /** From 0; the number of speakers when the first one plays again. */
  index: number;
  id: string;
  again: boolean;
}

/** Whose tone plays now. The first speaker plays once more at the end, to check the clocks. */
export function turnOf({ current_speaker: id, speakers, step }: RunStatus): Turn | null {
  if (id === null) return null;
  const again = step === 'check';
  return { index: again ? speakers.length : speakers.indexOf(id), id, again };
}

/** All tones have played: it can't be cancelled any more, and noise does no harm. */
export const allPlayed = ({ state, current_speaker, progress }: RunStatus): boolean =>
  state === 'analyzing' || (current_speaker === null && progress > PLAYING - 0.01);

type InputDevice = Schemas['InputDeviceInfo'];

/**
 * The names of the inputs that can record. The loopback and the monitors hear what the computer
 * plays, not the room.
 */
export function microphones(
  devices: readonly Pick<InputDevice, 'name' | 'device_type'>[],
): string[] {
  const names = devices
    .filter((d) => d.device_type !== 'loopback' && d.device_type !== 'monitor')
    .map((d) => d.name);
  return [...new Set(names)];
}

/** The microphone of a phone has the phone's id for its name (`PhoneMicrophone.kt`). */
export const isPhone = (input: string | null | undefined): boolean =>
  input?.startsWith('phone-') ?? false;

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
