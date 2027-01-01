/**
 * The batteries of speakers. Only what a speaker or its system reports: an output that isn't in
 * the daemon's list has no battery, or doesn't say, and then the app shows none.
 */
import type { Schemas } from '../api';
import { outputName } from '../room/wiring';
import type { Wiring, WiringSource } from '../room/wiring';

export type Battery = Pick<Schemas['Battery'], 'percent' | 'charging'>;
/** By output. */
export type Batteries = Readonly<Record<string, Battery>>;

/** At this charge and under, people are told to charge it. */
export const LOW_PERCENT = 20;
/** And here that it is about to stop. */
export const CRITICAL_PERCENT = 5;

/** On its charger it won't stop, however empty it is. */
export const isLow = ({ percent, charging }: Battery): boolean =>
  percent <= LOW_PERCENT && charging !== true;
export const isCritical = (battery: Battery): boolean =>
  battery.percent <= CRITICAL_PERCENT && isLow(battery);

/** As it stands beside the glyph: "72%", "18% charge soon". */
export const writeBattery = (battery: Battery): string =>
  `${battery.percent}%${isLow(battery) ? ' charge soon' : ''}`;

/** What the glyph says, in words: "Battery 72 percent", "Battery 9 percent, charging". */
export const describeBattery = ({ percent, charging }: Battery): string =>
  `Battery ${percent} percent${charging ? ', charging' : ''}`;

/** The battery each speaker of the layout plays on, by speaker. */
export function bySpeaker(
  source: WiringSource,
  wiring: Wiring,
  batteries: Batteries,
): Readonly<Record<string, Battery>> {
  const found: Record<string, Battery> = {};
  for (const { id, state, route } of wiring.speakers) {
    const output = wiring.mode === 'auto' ? source.defaultSink : route?.sink_id;
    const battery = state === 'unwired' || !output ? undefined : batteries[output];
    if (battery) found[id] = battery;
  }
  // Network speakers that were started as one speaker of the room have no wire.
  for (const { id, mode } of source.listeners ?? []) {
    const speaker = /^channel:(.*)$/.exec(mode)?.[1];
    const battery = batteries[id];
    if (speaker !== undefined && battery) found[speaker] = battery;
  }
  return found;
}

/** What people call what has the battery: the one speaker of the room that it is, or its name. */
export function batteryOwner(
  output: string,
  {
    sinks,
    listeners,
    wiring,
  }: {
    sinks: readonly Schemas['SinkInfo'][] | undefined;
    listeners: readonly Schemas['Listener'][] | undefined;
    wiring: Wiring | null;
  },
): string {
  const [speaker, ...more] = wiring?.speakers.filter((s) => s.route?.sink_id === output) ?? [];
  if (speaker && !more.length) return speaker.name;
  const listener = listeners?.find((l) => l.id === output);
  if (listener?.name) return listener.name;
  const sink = sinks?.find((s) => s.id === output);
  // These stand for whatever the sound server plays on, and their names say nothing.
  if (/^cpal:(default|pipewire|pulse)$/.test(output)) return 'The Bluetooth speaker';
  return sink ? outputName(sink).text.replace(/^.*? · /, '') : output.replace(/^[a-z0-9]+:/, '');
}
