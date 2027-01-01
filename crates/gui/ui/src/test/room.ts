/** Speakers, outputs and saved layouts for tests, and a mock daemon that keeps them. */
import type { Schemas } from '../api/client';
import type { MockDaemon } from './mockDaemon';
import { readPresets } from './presets';

type Sink = Schemas['SinkInfo'];
type SavedLayout = Schemas['SavedLayout'];
interface BassChange {
  lfe_gain_db?: number;
  speakers?: { id: string; size?: Schemas['SpeakerSize']; crossover_hz?: number }[];
}

const LABELS = labels();

/** Speakers with the ids, names and angles of the presets. */
export function speakers(...ids: string[]): Schemas['LayoutSpeaker'][] {
  return ids.map((id) => {
    const known = LABELS.get(id);
    if (!known) throw new Error(`No preset has a speaker ${id}`);
    return known;
  });
}

function labels() {
  const byId = new Map<string, Schemas['LayoutSpeaker']>();
  for (const preset of readPresets()) {
    for (const speaker of preset.speakers) {
      if (byId.has(speaker.id)) continue;
      byId.set(speaker.id, {
        ...speaker,
        max_spl_db: 110,
        latency: 0,
        role: speaker.id,
        position: {},
      });
    }
  }
  return byId;
}

export function sink(
  id: string,
  kind: Sink['kind'],
  name: string,
  channels: number,
  part: Partial<Sink> = {},
): Sink {
  const zone = kind === 'dlna' || kind === 'cast' || kind === 'http_stream';
  return {
    id,
    kind,
    name,
    channels,
    capabilities: {
      discrete_channels: !zone,
      max_channels: channels,
      sample_rates: [48_000],
      stereo_zone: zone,
    },
    clock_domain: id,
    is_default: false,
    ...part,
  };
}

/** A Bluetooth output: a stereo zone, or one speaker of the room. */
export function bluetooth(id: string, name: string, oneSpeaker = false): Sink {
  const plain = sink(id, 'local_device', name, oneSpeaker ? 1 : 2);
  return {
    ...plain,
    capabilities: {
      ...plain.capabilities,
      discrete_channels: oneSpeaker,
      stereo_zone: !oneSpeaker,
    },
    local: {
      bluetooth: true,
      use_as: oneSpeaker ? 'one_speaker' : 'stereo_zone',
      expected_latency_ms: 200,
      speaker_channels: oneSpeaker ? 1 : 2,
      channel_order: 'wave',
    },
  };
}

/** LE Audio headphones or speakers, found by the daemon. */
export function leAudio(id: string, name: string): Sink {
  const it = bluetooth(id, name);
  if (it.local) it.local = { ...it.local, le_audio: true, expected_latency_ms: 100 };
  return it;
}

/** A surround output on Linux: stereo until more is asked for, in ALSA's order. */
export function alsa(speakerChannels: number): Sink {
  const plain = sink('cpal:default', 'local_device', 'default', 2);
  return {
    ...plain,
    // A sound server takes any number of channels.
    capabilities: { ...plain.capabilities, max_channels: 32 },
    local: {
      bluetooth: false,
      use_as: 'speakers',
      expected_latency_ms: 0,
      speaker_channels: speakerChannels,
      channel_order: 'alsa',
    },
  };
}

export const hdmi = sink('cpal:HDMI', 'local_device', 'HDMI', 8);

export function presets(): Schemas['LayoutPresetList'] {
  const group = (id: string, name: string) => ({ id, name, description: '' });
  return {
    groups: [group('small-rooms', 'Small rooms'), group('bs2051', 'ITU-R BS.2051')],
    presets: readPresets()
      .filter((p) => ['stereo', '2.1', '5.1', '5.1.4'].includes(p.name))
      .map(({ name, speakers: placed }) => ({
        id: name,
        name: name === 'stereo' ? 'Stereo' : name,
        aliases: name === '5.1.4' ? ['4+5+0'] : [],
        groups: [name.startsWith('5') ? 'bs2051' : 'small-rooms'],
        source: '',
        speakers: placed.map((s) => ({
          ...s,
          max_spl_db: 110,
          latency: 0,
          role: s.id,
          position: {},
        })),
      })),
  };
}

/** What the Room view and the editor need from the daemon, kept in memory. */
export class MockRoom {
  sinks: Sink[] = [hdmi];
  saved: SavedLayout[] = [];
  /** Bodies of the calls that changed something, by route. */
  readonly sent: [route: string, body: unknown][] = [];
  private readonly daemon: MockDaemon;

  constructor(daemon: MockDaemon) {
    this.daemon = daemon;
    daemon.topics.sinks = { default_sink: hdmi.id, active: [] };
    daemon.on('GET /sinks', () => ({
      body: { sinks: this.sinks, ...daemon.topics.sinks, active: [] },
    }));
    daemon.on('GET /dlna', () => ({ body: { enabled: true, renderers: [] } }));
    daemon.on('GET /cast', () => ({ body: { enabled: true, devices: [] } }));
    daemon.on('GET /streams', () => ({ body: { streams: [] } }));
    daemon.on('GET /layouts/presets', () => ({ body: presets() }));
    daemon.on('GET /layouts', () => ({
      body: {
        active: this.active,
        layouts: this.saved.map(({ id, name, based_on, speakers: all }) => ({
          id,
          name,
          based_on,
          speaker_count: all.length,
          active: id === this.active,
        })),
      },
    }));
    this.change('POST /routing', (body) => {
      const { routes } = body as { routes: Schemas['Route'][] };
      daemon.change('speakers', { routing_mode: routes.length ? 'manual' : 'auto', routes });
      return { body: {} };
    });
    this.change('POST /sinks/use', (body) => {
      const { sink_id, use_as } = body as { sink_id: string; use_as?: string | null };
      const old = this.sinks.find((s) => s.id === sink_id);
      if (!old) return { status: 404 };
      const next = bluetooth(old.id, old.name, use_as === 'one_speaker');
      this.sinks = this.sinks.map((s) => (s === old ? next : s));
      if (use_as === 'one_speaker') daemon.zones = daemon.zones.filter((z) => z !== sink_id);
      return { body: { sink: next } };
    });
    this.change('POST /routing/test-tone', (body) => {
      const { speaker_id } = body as { speaker_id: string | null };
      daemon.change('speakers', { test_tone: speaker_id });
      return { body: { test_tone: speaker_id } };
    });
    this.change('POST /zones', (body) => {
      daemon.zones = (body as Schemas['Zones']).zones;
      daemon.change('sinks', {
        active: daemon.zones.map((id) => ({ id, channels: 2, master: false })),
      });
      return { body };
    });
    this.change('POST /bass', (body) => this.bass(body as BassChange));
    this.change('POST /layouts', (body) => this.add(body as Schemas['LayoutRequest']));
    this.change('POST /layouts/import', (body) =>
      this.add((body as Schemas['LayoutFile']).layout as Schemas['LayoutRequest']),
    );
  }

  /** Answer `route` and note its body in `sent`. */
  change(route: string, handler: Parameters<MockDaemon['on']>[1]): void {
    this.daemon.on(route, (body) => {
      this.sent.push([route, body]);
      return handler(body);
    });
  }

  /** Save a layout, as `POST /layouts` does. */
  save(name: string, ids: string[], based_on?: string): SavedLayout {
    const { body } = this.add({
      name,
      speakers: speakers(...ids),
      ...(based_on ? { based_on } : {}),
    });
    return body;
  }

  use(id: string): SavedLayout {
    const layout = this.saved.find((s) => s.id === id);
    if (!layout) throw new Error(`No layout ${id}`);
    this.daemon.layout = layout;
    this.daemon.change('speakers', {
      active_layout: id,
      layout_speakers: layout.speakers.map((s) => s.id),
    });
    return { ...layout, active: true, routing_mode: 'auto', needs_wiring: [] };
  }

  private bass({ lfe_gain_db, speakers: changes = [] }: BassChange) {
    const bass = this.daemon.topics.config.bass as Schemas['BassStatus'];
    const byId = new Map(bass.settings.speakers?.map((s) => [s.speaker_id, s]));
    for (const { id, ...change } of changes) {
      const now = byId.get(id) ?? { speaker_id: id, size: 'large', crossover_hz: 80 };
      byId.set(id, { ...now, ...change });
    }
    const settings = {
      lfe_gain_db: lfe_gain_db ?? bass.settings.lfe_gain_db,
      speakers: [...byId.values()],
    };
    this.daemon.change('config', { bass: { ...bass, settings } });
    return { body: {} };
  }

  private get active() {
    return this.daemon.topics.speakers.active_layout;
  }

  private add(request: Schemas['LayoutRequest']) {
    const id = String(request.name).toLowerCase().replaceAll(' ', '-');
    const layout = { ...request, id, active: false } as SavedLayout;
    this.saved.push(layout);
    this.daemon.on(`GET /layouts/${id}`, () => ({ body: this.saved.find((s) => s.id === id) }));
    this.change(`POST /layouts/${id}/activate`, () => ({ body: this.use(id) }));
    this.change(`PUT /layouts/${id}`, (body) => {
      const next = { ...layout, ...(body as object), active: id === this.active };
      this.saved = this.saved.map((s) => (s.id === id ? next : s));
      return { body: next.active ? this.use(id) : next };
    });
    this.change(`DELETE /layouts/${id}`, () => {
      this.saved = this.saved.filter((s) => s.id !== id);
      if (this.active === id) this.daemon.change('speakers', { active_layout: null });
      return { status: 200 };
    });
    return { status: 201, body: layout };
  }
}
