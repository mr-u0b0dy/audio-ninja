/**
 * Which output each speaker plays on, in the words the Room view uses, and the changes to it.
 *
 * Wired automatically, the speakers take the channels of one output in the layout's order. Wired
 * by hand, each has a route or is silent. The daemon takes all routes at once, so changing one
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
};
/** The daemon ends these names with the kind and any trouble: "den-pi (Snapcast, not connected)". */
const NAMED = /^(.*) \((?:network speaker|Snapcast|Sendspin|DLNA, stereo zone)(?:, (.*))?\)$/;

export function outputName({ kind, name }: Pick<Sink, 'kind' | 'name'>): OutputName {
  if (kind === 'null') return { text: `${KINDS.null}, no sound`, trouble: null };
  const [, who = name, trouble = null] = NAMED.exec(name) ?? [];
  // These two put the name in quotes: AES67 stream "amp" (8 ch).
  const quoted = /^(?:AES67|HTTP) stream "(.*)" \(/.exec(who)?.[1];
  return { text: `${KINDS[kind]} · ${quoted ?? who}`, trouble };
}

/** Outputs a single speaker can be wired to. Stereo zones play a mix of everything instead. */
export const canCarrySpeakers = ({ capabilities }: Pick<Sink, 'capabilities'>): boolean =>
  capabilities.discrete_channels && !capabilities.stereo_zone;

export type WiringState =
  | 'ok'
  /** In the setup, but the daemon has no such output now. */
  | 'missing'
  /** Known, but it isn't connected or reports a problem. */
  | 'trouble'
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
}

/** The routes someone chose, those that can't play now included. Empty when wired automatically. */
export function chosenRoutes({ speakers, storedRoutes }: WiringSource): readonly Route[] {
  if (speakers.routing_mode === 'auto') return [];
  return storedRoutes?.length ? storedRoutes : speakers.routes;
}

function channelText(sink: Sink | undefined, channel: number): string {
  // Speakers with one channel have nothing to tell apart.
  return sink && sink.capabilities.max_channels <= 1 ? '' : `, channel ${channel + 1}`;
}

/** How many channels an automatic wiring has to give out. */
function autoChannels({ sinks, defaultSink, active }: WiringSource): number {
  return (
    active.find((s) => s.id === defaultSink)?.channels ??
    sinks.find((s) => s.id === defaultSink)?.channels ??
    0
  );
}

export function wiringOf(source: WiringSource): Wiring {
  const { layout, sinks, defaultSink } = source;
  const mode = source.speakers.routing_mode;
  const sinkOf = (id: string) => sinks.find((s) => s.id === id);
  const auto = defaultSink === null ? undefined : sinkOf(defaultSink);
  const autoName = auto ? outputName(auto) : null;
  const channels = autoChannels(source);
  const routes = chosenRoutes(source);
  const folded = layout.speakers.length > channels;

  const speakers = layout.speakers.map(({ id, name }, index): WiredSpeaker => {
    const none = { id, name, trimDb: 0, delayMs: 0, route: null };
    if (mode === 'auto') {
      if (!auto || !autoName) {
        return { ...none, state: 'missing', output: defaultSink ?? '', problem: 'No output' };
      }
      return {
        ...none,
        state: autoName.trouble ? 'trouble' : 'ok',
        output: autoName.text + (folded ? ', mixed' : channelText(auto, index)),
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
    const { text, trouble } = outputName(sink);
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
  /** Other speakers that play now and won't afterwards: an automatic mix has no routes. */
  silenced: string[];
  /** Other speakers whose missing output the daemon would refuse: their wiring is dropped. */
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
    layout.speakers.forEach(({ id }, channel) => {
      if (id === speakerId) return;
      if (auto && canCarrySpeakers(auto) && channel < auto.capabilities.max_channels) {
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
      if (sinks.some((s) => s.id === route.sink_id)) result.routes.push(route);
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
