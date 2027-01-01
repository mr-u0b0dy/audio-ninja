/**
 * Which output each speaker plays on, in the words the Room view uses, and the changes to it.
 *
 * Wired automatically, the speakers share the channels of one output, and what a speaker without a
 * channel would play goes to the others. Wired by hand, each has a route or is silent. The daemon takes all routes at once, so changing one
 * speaker of an automatic wiring writes down the others too.
 */
import type { Schemas } from '../api';

type Route = Schemas['Route'];
type Sink = Schemas['SinkInfo'];

export interface OutputName {
  /** "This computer · HDMI", "Snapcast · den-pi". */
  text: string;
  /** Why it can't play now, such as "not connected". */
  trouble: string | null;
}

const KINDS: Record<Sink['kind'], string> = {
  local_device: 'This computer',
  null: 'Test output',
  snapcast: 'Snapcast',
  network_speaker: 'Audio Ninja speaker',
  sendspin: 'Sendspin',
  aes67: 'AES67',
  http_stream: 'Network stream',
  dlna: 'DLNA',
  cast: 'Google Cast',
};
/** The daemon ends these names with the kind and any trouble: "den-pi (Snapcast, not connected)". */
const NAMED =
  /^(.*) \((?:network speaker|headphones|stereo zone|Snapcast|Sendspin|DLNA, stereo zone|Google Cast, stereo zone)(?:, (.*))?\)$/;

export function outputName({
  kind,
  name,
  local,
}: Pick<Sink, 'kind' | 'name' | 'local'>): OutputName {
  if (local?.le_audio) return { text: `LE Audio · ${name}`, trouble: null };
  if (local?.bluetooth) return { text: `Bluetooth · ${name}`, trouble: null };
  if (kind === 'null') return { text: `${KINDS.null}, no sound`, trouble: null };
  // These two put the name in quotes: AES67 stream "amp" (8 ch).
  const quoted = /^(?:AES67|HTTP) stream "(.*)" \(/.exec(name)?.[1];
  if (quoted !== undefined) return { text: `${KINDS[kind]} · ${quoted}`, trouble: null };
  const [, who = name, trouble = null] = NAMED.exec(name) ?? [];
  return { text: `${KINDS[kind]} · ${who}`, trouble };
}

/** What the daemon says about a zone it plays on over the network: DLNA and Google Cast. */
export type ZoneDevice = Pick<
  Schemas['DlnaRenderer'] | Schemas['CastDevice'],
  'id' | 'name' | 'latency_ms' | 'state' | 'last_error'
>;

export function whyNotPlaying(device: ZoneDevice | undefined): string | null {
  if (device?.state === 'taken_over') {
    return 'Something else plays on it. Switch its zone off and on to take it back.';
  }
  return device?.state === 'error' ? (device.last_error ?? 'Not playing') : null;
}

/** Outputs a single speaker can be wired to. Stereo zones play a mix of everything instead. */
export const canCarrySpeakers = ({ capabilities }: Pick<Sink, 'capabilities'>): boolean =>
  capabilities.discrete_channels && !capabilities.stereo_zone;

/** A Bluetooth output plays a mix of everything unless it is made one speaker, which the daemon
 * has to be told first. */
export const canBeOneSpeaker = ({ local }: Pick<Sink, 'local'>): boolean =>
  local?.bluetooth ?? false;

export const isOneSpeaker = ({ local }: Pick<Sink, 'local'>): boolean =>
  local?.use_as === 'one_speaker';

/** Outputs everything can play on while speakers aren't wired one by one: any of the daemon's
 * computer, stereo or not, and those that take speakers. */
export const canPlayRoom = (sink: Pick<Sink, 'capabilities' | 'local'>): boolean =>
  canCarrySpeakers(sink) || sink.local !== undefined;

/** What a network speaker asked for is a mix of the whole layout, not one speaker's channel. */
export const isMix = (mode: string): boolean => !mode.startsWith('channel:');

export type WiringState =
  | 'ok'
  /** In the setup, but the daemon has no such output now. */
  | 'missing'
  /** Known, but it isn't connected or reports a problem. */
  | 'trouble'
  /** It plays nothing: no route, or no channel left in an automatic wiring. */
  | 'unwired';

export interface WiredSpeaker {
  id: string;
  name: string;
  state: WiringState;
  /** Where it plays; for `trouble`, where it should. */
  output: string;
  /** Said first and in red: "Not found". */
  problem: string | null;
  trimDb: number;
  delayMs: number;
  route: Route | null;
}

export interface Wiring {
  mode: 'auto' | 'manual';
  speakers: WiredSpeaker[];
  /** What an automatic wiring plays on; null when there is none. */
  autoOutput: string | null;
}

export interface WiringSource {
  layout: Pick<Schemas['SpeakerLayout'], 'speakers'>;
  speakers: Pick<Schemas['SpeakersEvent'], 'routing_mode' | 'routes'>;
  /** From the setup file: it also has the routes to outputs that are missing now. */
  storedRoutes: readonly Route[] | undefined;
  sinks: readonly Sink[];
  defaultSink: string | null;
  active: Schemas['SinksEvent']['active'];
  /** Network speakers that ask for what they hear. */
  listeners?: readonly Pick<Schemas['Listener'], 'id' | 'mode'>[] | undefined;
}

/** Asked for a mix, an output takes no route; one it had waits until it stops asking. */
export const playsMix = ({ listeners }: WiringSource, sinkId: string): boolean =>
  listeners?.some((l) => l.id === sinkId && isMix(l.mode)) ?? false;

/** The routes someone chose, those that can't play now included. Empty when wired automatically. */
export function chosenRoutes({ speakers, storedRoutes }: WiringSource): readonly Route[] {
  if (speakers.routing_mode === 'auto') return [];
  return storedRoutes?.length ? storedRoutes : speakers.routes;
}

function channelText(sink: Sink | undefined, channel: number): string {
  // Speakers with one channel have nothing to tell apart.
  return sink && sink.capabilities.max_channels <= 1 ? '' : `, channel ${channel + 1}`;
}

const BED = ['M+030', 'M-030', 'M+000', 'LFE1'];
/** What the channels of an ordinary output with 1 to 8 of them are for, in order. */
const USUAL: Record<number, readonly string[]> = {
  1: ['M+000'],
  2: ['M+030', 'M-030'],
  3: ['M+030', 'M-030', 'M+000'],
  4: ['M+030', 'M-030', 'M+135', 'M-135'],
  5: ['M+030', 'M-030', 'M+000', 'M+110', 'M-110'],
  6: [...BED, 'M+110', 'M-110'],
  7: [...BED, 'M+180', 'M+110', 'M-110'],
  8: [...BED, 'M+135', 'M-135', 'M+090', 'M-090'],
};

/** How wide an output opens for `speakers` speakers that share it: `SinkInfo::channels_for`. */
const channelsFor = ({ channels, local }: Pick<Sink, 'channels' | 'local'>, speakers: number) =>
  Math.max(channels, Math.min(speakers, local?.speaker_channels ?? 0));

/** An output's channel for `channel` of `channels` in the usual order: `ChannelOrder` in
 * `crates/core/src/sink/local.rs`. ALSA has the first surrounds before the centre and the LFE. */
function deviceChannel(sink: Pick<Sink, 'local'>, channel: number, channels: number): number {
  if (sink.local?.channel_order !== 'alsa' || channels < 5) return channel;
  const alsa: Record<number, readonly number[]> = {
    5: [0, 1, 4, 2, 3],
    7: [0, 1, 4, 5, 6, 2, 3],
  };
  return (alsa[channels] ?? [0, 1, 4, 5, 2, 3])[channel] ?? channel;
}

/**
 * The channel of the default output each speaker gets when wired automatically, or null when there
 * is none left: `SinkInfo::auto_channels` in `crates/core/src/sink/mod.rs`. The API doesn't tell.
 */
export function autoChannels({ layout, sinks, defaultSink, active }: WiringSource) {
  const { speakers } = layout;
  const sink = sinks.find((s) => s.id === defaultSink);
  const channels =
    active.find((s) => s.id === defaultSink)?.channels ??
    (sink ? channelsFor(sink, speakers.length) : 0);
  const usual = USUAL[channels] ?? [];
  const own = speakers.map(({ label }) => usual.indexOf(label ?? ''));
  const wires = own.every((channel) => channel >= 0)
    ? own
    : speakers.map((_, index) => (index < channels ? index : null));
  if (!sink) return wires;
  return wires.map((channel) => channel && deviceChannel(sink, channel, channels));
}

export function wiringOf(source: WiringSource): Wiring {
  const { layout, sinks, defaultSink } = source;
  const mode = source.speakers.routing_mode;
  const sinkOf = (id: string) => sinks.find((s) => s.id === id);
  const auto = defaultSink === null ? undefined : sinkOf(defaultSink);
  const autoName = auto ? outputName(auto) : null;
  const channels = autoChannels(source);
  const routes = chosenRoutes(source);

  const speakers = layout.speakers.map(({ id, name }, index): WiredSpeaker => {
    const none = { id, name, trimDb: 0, delayMs: 0, route: null };
    if (mode === 'auto') {
      if (!auto || !autoName) {
        return { ...none, state: 'missing', output: defaultSink ?? '', problem: 'No output' };
      }
      const channel = channels[index] ?? null;
      if (channel === null) {
        return { ...none, state: 'unwired', output: autoName.text, problem: 'No channel left' };
      }
      return {
        ...none,
        state: autoName.trouble ? 'trouble' : 'ok',
        output: autoName.text + channelText(auto, channel),
        problem: autoName.trouble && sentence(autoName.trouble),
      };
    }
    const route = routes.find((r) => r.speaker_id === id);
    if (!route) return { ...none, state: 'unwired', output: '', problem: 'Not wired' };
    const wired = { ...none, route, trimDb: route.trim_db, delayMs: route.delay_ms };
    const sink = sinkOf(route.sink_id);
    if (!sink) {
      return { ...wired, state: 'missing', output: plainId(route.sink_id), problem: 'Not found' };
    }
    const { text, trouble: away } = outputName(sink);
    const mix = playsMix(source, sink.id) ? 'plays its own mix' : null;
    const zone = sink.capabilities.stereo_zone ? 'plays a stereo mix' : null;
    const trouble = away ?? mix ?? zone;
    return {
      ...wired,
      state: trouble ? 'trouble' : 'ok',
      output: text + channelText(sink, route.channel),
      problem: trouble && sentence(trouble),
    };
  });
  return { mode, speakers, autoOutput: autoName?.text ?? null };
}

const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** `cpal:HDMI 1` without its prefix: the name is all that is left of an output that is gone. */
const plainId = (id: string) => id.replace(/^[a-z0-9]+:/, '') || id;

/** What the wiring form sets for one speaker. No `sinkId` leaves it silent. */
export interface WiringChange {
  sinkId: string | null;
  channel: number;
  trimDb: number;
  delayMs: number;
}

export interface NewRoutes {
  routes: Route[];
  /** Other speakers without a channel, whose sound the rest plays until now. */
  silenced: string[];
  /** Other speakers whose output is missing or plays a mix: the daemon would refuse their wiring,
   * so it is dropped. */
  dropped: string[];
}

/** All routes after `change` to `speakerId`; the others stay as they are where they can. */
export function changeRoutes(
  source: WiringSource,
  speakerId: string,
  change: WiringChange,
): NewRoutes {
  const { layout, sinks, defaultSink } = source;
  const others = layout.speakers.map((s) => s.id).filter((id) => id !== speakerId);
  const result: NewRoutes = { routes: [], silenced: [], dropped: [] };

  if (source.speakers.routing_mode === 'auto') {
    const auto = sinks.find((s) => s.id === defaultSink);
    const channels = autoChannels(source);
    layout.speakers.forEach(({ id }, index) => {
      if (id === speakerId) return;
      const channel = channels[index] ?? null;
      if (auto && canCarrySpeakers(auto) && channel !== null) {
        result.routes.push({
          speaker_id: id,
          sink_id: auto.id,
          channel,
          trim_db: 0,
          delay_ms: 0,
        });
      } else result.silenced.push(id);
    });
  } else {
    for (const route of chosenRoutes(source)) {
      if (!others.includes(route.speaker_id)) continue;
      const takes = (s: Sink) => canCarrySpeakers(s) || playsMix(source, s.id);
      if (sinks.some((s) => s.id === route.sink_id && takes(s))) result.routes.push(route);
      else result.dropped.push(route.speaker_id);
    }
  }

  if (change.sinkId !== null) {
    // Room correction belongs to the speaker, so it moves along to another output.
    const peq = chosenRoutes(source).find((r) => r.speaker_id === speakerId)?.peq;
    result.routes.push({
      speaker_id: speakerId,
      sink_id: change.sinkId,
      channel: change.channel,
      trim_db: change.trimDb,
      delay_ms: change.delayMs,
      ...(peq?.length ? { peq } : {}),
    });
  }
  return result;
}

/** "2.1 s behind", "40 ms behind"; null when it isn't. */
export function describeDelay(ms: number | undefined): string | null {
  if (ms === undefined || ms < 1) return null;
  return ms < 100 ? `${Math.round(ms)} ms behind` : `${(ms / 1000).toFixed(1)} s behind`;
}
