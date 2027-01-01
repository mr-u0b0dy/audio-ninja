import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';

import { DaemonProvider } from '../api';
import { mockHealth } from '../test/health';
import { MockDaemon } from '../test/mockDaemon';
import { MockRoom, bluetooth, hdmi, sink, speakers } from '../test/room';
import { setWidth } from '../test/viewport';
import { Health } from '../views/Health';
import { NowPlaying } from '../views/NowPlaying';
import { Room } from '../views/Room';
import { BatteryNotice } from './BatteryNotice';
import { batteryOwner, describeBattery, isCritical, isLow } from './battery';
import type { Battery } from './battery';
import { TOLD_STORAGE_KEY, loadTold } from './told';

const PHONE = 'rtp:pixel';
const PATIO = 'cpal:Patio';
const AT = { updated_at: 1_798_786_800_000 };

let daemon: MockDaemon;
let room: MockRoom;
const user = userEvent.setup();

beforeEach(() => {
  window.localStorage.clear();
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  mockHealth(daemon);
  daemon.layout = { name: '2.1', based_on: '2.1', speakers: speakers('FL', 'FR', 'LFE') };
  const phone = sink(PHONE, 'network_speaker', 'Pixel 9 (network speaker)', 1);
  room.sinks = [hdmi, phone, bluetooth(PATIO, 'Patio')];
  daemon.zones = [PATIO];
  const route = { channel: 0, trim_db: 0, delay_ms: 0 };
  daemon.topics.speakers = {
    ...daemon.topics.speakers,
    routing_mode: 'manual',
    routes: [
      { ...route, speaker_id: 'FL', sink_id: hdmi.id },
      { ...route, speaker_id: 'FR', sink_id: PHONE },
    ],
  };
});

/** By output; the sinks event is sent with them. */
function charge(batteries: Record<string, Battery>) {
  const all = Object.entries(batteries).map(([id, battery]) => [id, { ...battery, ...AT }]);
  daemon.topics.sinks = { ...daemon.topics.sinks, batteries: Object.fromEntries(all) };
}
const change = (batteries: Record<string, Battery>) => {
  act(() => {
    charge(batteries);
    daemon.change('sinks', {});
  });
};
async function open(view: 'room' | 'health' | 'now' | 'notice') {
  const store = daemon.store();
  const views = { room: <Room />, health: <Health />, now: <NowPlaying />, notice: null };
  const { unmount } = render(
    <DaemonProvider store={store}>
      <BatteryNotice />
      {views[view]}
    </DaemonProvider>,
  );
  await waitFor(() => {
    const { layout, sinkList, zones } = store.getState();
    for (const part of [layout, sinkList, zones]) expect(part).toBeDefined();
  });
  return unmount;
}
const full = (percent: number, charging: boolean | null = null): Battery => ({ percent, charging });
const row = (name: RegExp) => screen.findByRole('row', { name });

describe('a battery', () => {
  it('is low at 20 percent and about to end at 5, unless it is being charged', () => {
    const states = [21, 20, 6, 5, 0].map((p) => [isLow(full(p)), isCritical(full(p))]);
    expect(states).toEqual([
      [false, false],
      [true, false],
      [true, false],
      [true, true],
      [true, true],
    ]);
    expect(isLow(full(3, true)) || isCritical(full(3, true))).toBe(false);
    expect(describeBattery(full(3, true))).toBe('Battery 3 percent, charging');
  });

  it('belongs to what people call it', () => {
    const source = { sinks: room.sinks, listeners: [], wiring: null };
    expect(batteryOwner(PHONE, source)).toBe('Pixel 9');
    expect(batteryOwner(PATIO, source)).toBe('Patio');
    expect(batteryOwner('cpal:default', source)).toBe('The Bluetooth speaker');
    expect(batteryOwner('rtp:gone', source)).toBe('gone');
  });
});

describe('Room', () => {
  it('has the charge beside the speaker and in the zone, and nothing where none is known', async () => {
    charge({ [PHONE]: full(72, false), [PATIO]: full(18) });
    await open('room');
    const phone = await row(/Front right/);
    expect(within(phone).getByRole('img', { name: 'Battery 72 percent' })).toBeInTheDocument();
    expect(phone).toHaveTextContent('72%');
    expect(phone).not.toHaveTextContent('charge soon');
    expect(within(await row(/Front left/)).queryByRole('img')).toBeNull();

    const zone = screen.getByText('Patio').closest('label') as HTMLElement;
    expect(zone).toHaveTextContent('Bluetooth · 0.2 s behind · 18% charge soon');
    expect(screen.getByRole('button', { name: /^Front right.*battery 72 percent/ })).toBeVisible();
  });

  it('has it on a phone too, and says when it charges', async () => {
    setWidth(375);
    charge({ [PHONE]: full(9, true) });
    await open('room');
    const phone = await screen.findByRole('button', {
      name: /^Front right, FR, .*, 9%, .*, battery 9 percent, charging$/,
    });
    expect(phone).toHaveTextContent('9%');
    expect(phone).not.toHaveTextContent('charge soon');
  });

  it('shows the charge of headphones', async () => {
    const listener = { id: 'rtp:ears', name: 'Ears', mode: 'binaural', facing: 0, problem: null };
    daemon.topics.sinks = { ...daemon.topics.sinks, listeners: [listener] };
    charge({ 'rtp:ears': full(50) });
    await open('room');
    expect(await screen.findByText('Ears')).toBeInTheDocument();
    expect(screen.getByText(/facing the front/)).toHaveTextContent('50%');
  });

  it('does not ask for the outputs again at every percent', async () => {
    charge({ [PHONE]: full(72) });
    await open('room');
    const asked = () => daemon.requests.filter((r) => r === 'GET /sinks').length;
    const before = asked();
    change({ [PHONE]: full(71) });
    expect(await screen.findByText('71%')).toBeInTheDocument();
    await new Promise((done) => setTimeout(done, 80));
    expect(asked()).toBe(before);
  });
});

describe('Health', () => {
  it('lists what has to be charged in its summary', async () => {
    charge({ [PHONE]: full(72), [PATIO]: full(18) });
    await open('health');
    const patio = await row(/Patio/);
    expect(patio).toHaveTextContent('18% charge soon');
    expect(patio).toHaveAttribute('data-attention');
    expect(await row(/Pixel 9/)).toHaveTextContent('72%');
    expect(await row(/Pixel 9/)).not.toHaveAttribute('data-attention');
    expect(await row(/HDMI/)).not.toHaveTextContent('%');
    expect(screen.getByText(/things need attention/)).toHaveTextContent('one is low on battery');
  });
});

describe('Now playing', () => {
  it('has a badge on a speaker that is low', async () => {
    charge({ [PHONE]: full(20) });
    await open('now');
    await screen.findByRole('img', { name: /Front right.*battery 20 percent/ });
    expect(screen.getByText('20%')).toBeVisible();
    change({ [PHONE]: full(64) });
    await screen.findByRole('img', { name: /Front right.*battery 64 percent/ });
    expect(screen.queryByText(/\d%/)).toBeNull();
  });
});

describe('the warning', () => {
  it('comes once when a speaker is about to stop, and again only after a charge', async () => {
    charge({ [PHONE]: full(6) });
    const close = await open('notice');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.getByText('Battery low: Front right')).toHaveAttribute('aria-live', 'polite');

    change({ [PHONE]: full(5) });
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Front right will stop soon. Its battery is at 5%.',
    );
    await user.click(screen.getByRole('button', { name: 'OK' }));
    change({ [PHONE]: full(4) });
    expect(screen.queryByRole('alert')).toBeNull();
    // Not when the app is opened again, nor when the speaker was away for a moment.
    change({});
    close();
    await open('notice');
    change({ [PHONE]: full(3) });
    expect(screen.queryByRole('alert')).toBeNull();

    change({ [PHONE]: full(3, true) });
    change({ [PHONE]: full(2) });
    expect(screen.getByRole('alert')).toHaveTextContent('2%');
  });

  it('names all that are about to', async () => {
    charge({ [PHONE]: full(5), [PATIO]: full(1) });
    await open('notice');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Front right and Patio will stop soon. Their batteries are almost empty.',
    );
  });

  it('survives what it cannot read', () => {
    for (const kept of ['{', '{}', '[1,"a"]']) {
      window.localStorage.setItem(TOLD_STORAGE_KEY, kept);
      expect(loadTold(window.localStorage)).toEqual(kept.startsWith('[') ? ['a'] : []);
    }
    expect(loadTold(undefined)).toEqual([]);
  });
});
