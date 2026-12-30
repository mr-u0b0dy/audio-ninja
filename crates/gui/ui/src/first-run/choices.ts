/**
 * Where the sound can come out, which layouts fit, and how to wire the one that is chosen, so that
 * nobody has to know about channels.
 */
import type { Schemas } from '../api';
import { autoChannels, canPlayRoom, isMix, outputName } from '../room/wiring';

type Sink = Schemas['SinkInfo'];
type Preset = Schemas['LayoutPreset'];
type Route = Schemas['Route'];

/** One channel of one output: room for one speaker. */
export interface Slot {
  sinkId: string;
  channel: number;
}

export interface OutputChoice {
  id: string;
  name: string;
  detail: string;
  /** Null for several network speakers together. */
  sink: Sink | null;
  slots: Slot[];
  /** How many of the slots have a speaker, as far as the system tells: a Linux sound server takes
   * 32 channels for two speakers. */
  known: number;
}

const NETWORK: readonly Sink['kind'][] = ['snapcast', 'network_speaker', 'sendspin'];
const NETWORK_NAMES: Partial<Record<Sink['kind'], string>> = {
  snapcast: 'Snapcast',
  network_speaker: 'Audio Ninja',
  sendspin: 'Sendspin',
};
export const NETWORK_ID = '(network)';

/** Outputs to start with: those that can play now, network speakers as one. */
export function outputChoices(
  sinks: readonly Sink[],
  listeners: readonly Pick<Schemas['Listener'], 'id' | 'mode'>[] = [],
): OutputChoice[] {
  const able = sinks.filter(
    (s) =>
      canPlayRoom(s) &&
      outputName(s).trouble === null &&
      !listeners.some((l) => l.id === s.id && isMix(l.mode)),
  );
  const own = able.filter((s) => !NETWORK.includes(s.kind));
  // The test output plays nothing: only for a computer without any other.
  const real = own.filter((s) => s.kind !== 'null');
  const network = able.filter((s) => NETWORK.includes(s.kind));

  const choices = (real.length || network.length ? real : own).map((sink): OutputChoice => {
    const count = sink.capabilities.max_channels;
    const known = sink.local?.speaker_channels ?? count;
    return {
      id: sink.id,
      name: outputName(sink).text.replace(/^This computer · /, ''),
      detail: describeChannels(known),
      sink,
      slots: Array.from({ length: count }, (_, channel) => ({ sinkId: sink.id, channel })),
      known,
    };
  });
  if (network.length) {
    const kinds = NETWORK.flatMap((kind) => {
      const n = network.filter((s) => s.kind === kind).length;
      return n ? [`${n} ${NETWORK_NAMES[kind]}`] : [];
    });
    choices.push({
      id: NETWORK_ID,
      name: `${network.length} network speaker${network.length === 1 ? '' : 's'}`,
      detail: `${kinds.join(', ')}. Say which is which in the next step`,
      sink: null,
      slots: network.map((s) => ({ sinkId: s.id, channel: 0 })),
      known: network.length,
    });
  }
  return choices;
}

function describeChannels(count: number): string {
  if (count === 1) return 'One channel';
  if (count === 2) return 'Stereo';
  if (count >= 8) return `${count} channels. Good for 5.1 or 7.1${count >= 12 ? ', and more' : ''}`;
  if (count >= 6) return `${count} channels. Good for 5.1`;
  return `${count} channels`;
}

/** The presets an output has enough channels for. */
export const fitting = (presets: readonly Preset[], { slots }: OutputChoice): Preset[] =>
  presets.filter((p) => p.speakers.length <= slots.length);

/** Usual rooms, the largest first. */
const USUAL = ['7.1', '5.1', 'quad', '3.0', 'stereo', 'mono'];

/** What most people have on such an output. */
export function suggest(presets: readonly Preset[], choice: OutputChoice): Preset | undefined {
  const fits = fitting(presets, { ...choice, slots: choice.slots.slice(0, choice.known) });
  // An 8-channel output is most often a receiver, and most of those have a 5.1 set. Eight network
  // speakers are eight speakers.
  const usual = choice.sink ? USUAL.slice(1) : USUAL;
  for (const id of usual) {
    const preset = fits.find((p) => p.id === id);
    if (preset) return preset;
  }
  return fits[0];
}

/**
 * The routes for `preset` on `choice`. None leaves the daemon to wire it: that is best where the
 * output has the channels by itself. One that is stereo until asked for more (most HDMI outputs)
 * opens wider only for routes.
 */
export function routesFor(preset: Pick<Preset, 'speakers'>, choice: OutputChoice): Route[] {
  const { speakers } = preset;
  const { sink, slots } = choice;
  if (sink && speakers.length <= sink.channels) return [];
  const channels = sink
    ? autoChannels({
        layout: { speakers },
        speakers: { routing_mode: 'auto', routes: [] },
        storedRoutes: undefined,
        sinks: [{ ...sink, channels: speakers.length }],
        defaultSink: sink.id,
        active: [],
      })
    : speakers.map((_, index) => index);
  return speakers.flatMap(({ id }, index) => {
    const slot = slots[channels[index] ?? -1];
    return slot
      ? [
          {
            speaker_id: id,
            sink_id: slot.sinkId,
            channel: slot.channel,
            trim_db: 0,
            delay_ms: 0,
          },
        ]
      : [];
  });
}

/** Give `speakerId` the place `to`; whoever played there gets the one it leaves. */
export function swapRoutes(
  routes: readonly Route[],
  speakerId: string,
  to: Pick<Route, 'sink_id' | 'channel'>,
): Route[] {
  const from = routes.find((r) => r.speaker_id === speakerId);
  if (!from) return [...routes];
  return routes.map((route) => {
    if (route === from) return { ...route, sink_id: to.sink_id, channel: to.channel };
    if (route.sink_id !== to.sink_id || route.channel !== to.channel) return route;
    return { ...route, sink_id: from.sink_id, channel: from.channel };
  });
}
