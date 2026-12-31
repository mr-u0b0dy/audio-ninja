/** The phone as a speaker: only in the Android app, whose side `phone` stands for. */
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import type { PhoneSpeaker } from '../../phone';
import { ADDRESS, MockDaemon } from '../../test/mockDaemon';
import { MockRoom, speakers } from '../../test/room';
import { setWidth } from '../../test/viewport';
import { Room } from '../Room';

const user = userEvent.setup();
let daemon: MockDaemon;
let now: PhoneSpeaker;
const phone = { speaker: () => JSON.stringify(now), playHere: vi.fn(), stopHere: vi.fn() };

beforeEach(() => {
  window.location.hash = '#/room';
  window.localStorage.clear();
  setWidth(390);
  daemon = new MockDaemon();
  new MockRoom(daemon);
  daemon.layout = { name: '2.1', based_on: '2.1', speakers: speakers('FL', 'FR', 'LFE') };
  daemon.on('GET /info', () => ({ body: { speaker_port: 4850 } }));
  now = { state: 'off', ended: 0 };
  phone.playHere.mockClear();
  phone.stopHere.mockClear();
  vi.stubGlobal('AudioNinjaAndroid', phone);
});
afterEach(() => {
  vi.unstubAllGlobals();
});

async function open() {
  render(
    <DaemonProvider store={daemon.store()}>
      <Room />
    </DaemonProvider>,
  );
  return within(await screen.findByRole('region', { name: 'This phone' }));
}
const wished = () => JSON.parse(String(phone.playHere.mock.lastCall?.[0])) as object;
/** The page looks once a second. */
const soon = { timeout: 3000 };

it('is only in the Android app', async () => {
  vi.stubGlobal('AudioNinjaAndroid', undefined);
  render(
    <DaemonProvider store={daemon.store()}>
      <Room />
    </DaemonProvider>,
  );
  expect(await screen.findByRole('heading', { name: 'Stereo zones' })).toBeInTheDocument();
  expect(screen.queryByRole('region', { name: 'This phone' })).not.toBeInTheDocument();
  expect(daemon.requests).not.toContain('GET /info');
});

it('plays as headphones, and stops', async () => {
  const section = await open();
  expect(await section.findByRole('radio', { name: /^Headphones/ })).toBeChecked();
  await user.click(section.getByRole('button', { name: 'Play on this phone' }));
  expect(wished()).toEqual({ address: ADDRESS, port: 4850, mode: 'binaural' });
  expect(section.getByRole('button', { name: 'Starting…' })).toBeDisabled();

  now = { state: 'waiting', mode: 'binaural', output: 'phone', ended: 0 };
  expect(await section.findByText('Playing as headphones', {}, soon)).toBeInTheDocument();
  expect(section.getByRole('status')).toHaveTextContent('Ready. It joins in when music plays.');
  expect(section.getByText(/Plug in headphones/)).toBeInTheDocument();
  now = { ...now, state: 'playing', output: 'headphones' };
  expect(await section.findByText('In time with the room.', {}, soon)).toBeInTheDocument();
  expect(section.queryByText(/Plug in headphones/)).not.toBeInTheDocument();

  await user.click(section.getByRole('button', { name: 'Stop playing here' }));
  expect(phone.stopHere).toHaveBeenCalledOnce();
  now = { state: 'off', ended: 1 };
  expect(
    await section.findByRole('button', { name: 'Play on this phone' }, soon),
  ).toBeInTheDocument();
});

it('plays as a speaker of the room, and remembers which', async () => {
  let section = await open();
  await user.click(await section.findByRole('radio', { name: /^One speaker of the room/ }));
  await user.selectOptions(section.getByRole('combobox', { name: 'Speaker' }), 'Front right');
  await user.click(section.getByRole('button', { name: 'Play on this phone' }));
  expect(wished()).toMatchObject({ mode: 'channel:FR', speaker: 'Front right' });
  now = { state: 'playing', mode: 'channel:FR', output: 'other' };
  expect(await section.findByText('Playing as Front right', {}, soon)).toBeInTheDocument();

  cleanup();
  now = { state: 'off', ended: 1 };
  section = await open();
  expect(await section.findByRole('combobox', { name: 'Speaker' })).toHaveValue('FR');
});

it('takes a delay for Bluetooth headphones', async () => {
  now = { state: 'playing', mode: 'binaural', output: 'bluetooth', latency_ms: 200 };
  const section = await open();
  const delay = section.getByRole('textbox', { name: 'Bluetooth delay' });
  expect(delay).toHaveValue('200 ms');
  await waitFor(() => {
    expect(daemon.requests).toContain('GET /info');
  });
  await user.clear(delay);
  await user.type(delay, '260{Enter}');
  await waitFor(() => {
    expect(wished()).toMatchObject({ mode: 'binaural', latency_ms: 260 });
  });
});

it.each([
  ['unplugged', /headphones were unplugged/],
  ['other_app', /another app started/],
  ['quiet', /ten minutes without music/],
  ['busy', /with a call/],
] as const)('says why it stopped: %s', async (why, text) => {
  now = { state: 'playing', mode: 'stereo_zone' };
  const section = await open();
  expect(section.getByText('Playing in stereo')).toBeInTheDocument();
  act(() => {
    now = { state: 'off', why, ended: 1 };
  });
  expect(await section.findByText(text, {}, soon)).toBeInTheDocument();
});

it('says what is missing on the computer', async () => {
  daemon.on('GET /info', () => ({ body: { speaker_port: null } }));
  const section = await open();
  expect(await section.findByText('--speaker-port 4850 --timesync-port 4851')).toBeInTheDocument();
  expect(section.queryByRole('button')).not.toBeInTheDocument();
});

it('says so when the computer’s version can’t do it', async () => {
  daemon.on('GET /info', () => ({ body: { version: '0.2.0-rc.1' } }));
  const section = await open();
  expect(await section.findByText(/needs a newer Audio Ninja/)).toBeInTheDocument();
});
