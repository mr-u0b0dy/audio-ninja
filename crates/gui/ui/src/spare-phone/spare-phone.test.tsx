/** A spare phone that stays a speaker: the setup, and the one screen it has then. */
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { App } from '../App';
import { DaemonProvider } from '../api';
import type { PhoneSpeaker, PhoneStay } from '../phone';
import { ADDRESS, MockDaemon } from '../test/mockDaemon';
import { MockRoom, speakers } from '../test/room';
import { setWidth } from '../test/viewport';
import { ThemeProvider } from '../theme/ThemeProvider';
import { HOLD_MS } from './HoldButton';

const user = userEvent.setup();
let daemon: MockDaemon;
let now: PhoneStay;
let speaker: PhoneSpeaker;
let network: string;
const phone = {
  paint: vi.fn(),
  keep: () => true,
  recall: () => '',
  found: () => '[]',
  network: () => network,
  speaker: () => JSON.stringify(speaker),
  staying: () => JSON.stringify(now),
  stay: vi.fn((wish: string) => {
    const { name, mode, speaker } = JSON.parse(wish) as PhoneStay;
    now = { ...now, on: true, name, ...(mode ? { mode } : {}), ...(speaker ? { speaker } : {}) };
  }),
  leave: vi.fn(() => {
    now = { ...now, on: false };
  }),
  allowInTheDark: vi.fn(),
  allowOpening: vi.fn(),
  openSettings: vi.fn(),
};
/** The page looks once a second. */
const soon = { timeout: 3000 };

beforeEach(() => {
  window.location.hash = '#/room/spare-phone';
  window.localStorage.clear();
  setWidth(390);
  daemon = new MockDaemon();
  new MockRoom(daemon);
  daemon.layout = { name: '2.1', based_on: '2.1', speakers: speakers('FL', 'FR', 'LFE') };
  daemon.on('GET /info', () => ({ body: { speaker_port: 4850 } }));
  now = {
    on: false,
    name: 'Old phone',
    runs_in_the_dark: false,
    starts_by_itself: false,
    locked: true,
    charging: false,
  };
  speaker = { state: 'off' };
  network = 'ok';
  vi.clearAllMocks();
  vi.stubGlobal('AudioNinjaAndroid', phone);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const open = () =>
  render(
    <ThemeProvider>
      <DaemonProvider store={daemon.store()}>
        <App />
      </DaemonProvider>
    </ThemeProvider>,
  );

it('is set up once, and then shows nothing else', async () => {
  open();
  await screen.findByRole('option', { name: 'Front right' });
  await user.selectOptions(
    await screen.findByRole('combobox', { name: 'It plays' }),
    'Front right',
  );
  const name = screen.getByRole('textbox', { name: 'Name' });
  expect(name).toHaveValue('Old phone');
  await user.clear(name);
  await user.type(name, 'Shelf');
  const start = screen.getByRole('button', { name: 'Make it a speaker' });
  await waitFor(() => {
    expect(start).toBeEnabled();
  });
  await user.click(start);
  expect(JSON.parse(String(phone.stay.mock.lastCall?.[0]))).toEqual({
    address: ADDRESS,
    port: 4850,
    mode: 'channel:FR',
    speaker: 'Front right',
    name: 'Shelf',
  });
  expect(await screen.findByRole('heading', { level: 1, name: 'Front right' })).toBeInTheDocument();
  expect(screen.getByText('Shelf')).toBeInTheDocument();
  expect(screen.queryByRole('navigation')).not.toBeInTheDocument();
});

it('asks for what Android has to allow, and only for that', async () => {
  open();
  const list = within(await screen.findByRole('region', { name: /nobody near it/ }));
  await user.click(list.getByRole('button', { name: 'Allow it' }));
  expect(phone.allowInTheDark).toHaveBeenCalledOnce();
  await user.click(list.getByRole('button', { name: 'Open the switch' }));
  expect(phone.allowOpening).toHaveBeenCalledOnce();
  expect(list.getByText(/Turn off the PIN/)).toBeInTheDocument();
  expect(list.getByText('Keep it on a charger')).toBeInTheDocument();
  act(() => {
    now = { ...now, runs_in_the_dark: true, starts_by_itself: true, locked: false, charging: true };
  });
  expect(await screen.findByText(/^Android lets it start by itself/, {}, soon)).toBeInTheDocument();
});

it('can’t start without the daemon’s option', async () => {
  daemon.on('GET /info', () => ({ body: { speaker_port: null } }));
  open();
  expect(await screen.findByText('--speaker-port 4850 --timesync-port 4851')).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Make it a speaker' })).toBeDisabled();
});

it('says how it does, also without a daemon', async () => {
  now = { ...now, on: true, mode: 'stereo_zone' };
  speaker = { state: 'playing' };
  open();
  expect(screen.getByRole('heading', { level: 1, name: 'Stereo' })).toBeInTheDocument();
  const status = screen.getAllByRole('status')[0];
  expect(status).toHaveTextContent('In time with the room.');
  speaker = { state: 'connecting' };
  await waitFor(() => {
    expect(status).toHaveTextContent('Looking for the computer. It keeps trying by itself.');
  }, soon);
  network = 'offline';
  await waitFor(() => {
    expect(status).toHaveTextContent('No Wi-Fi. It plays again once the Wi-Fi is back.');
  }, soon);
  network = 'ok';
  speaker = { state: 'away' };
  await waitFor(() => {
    expect(status).toHaveTextContent('Silent while another app plays.');
  }, soon);
});

it.each([
  ['a finger', { down: 'pointerDown', up: 'pointerUp' }],
  ['a key', { down: 'keyDown', up: 'keyUp' }],
] as const)('is left by holding the button, with %s', (_, { down, up }) => {
  vi.useFakeTimers();
  now = { ...now, on: true };
  open();
  const button = screen.getByRole('button', { name: 'Hold to stop being a speaker' });
  const key = { key: 'Enter' };
  fireEvent[down](button, key);
  act(() => vi.advanceTimersByTime(HOLD_MS - 100));
  fireEvent[up](button, key);
  act(() => vi.advanceTimersByTime(HOLD_MS));
  expect(phone.leave).not.toHaveBeenCalled();
  expect(screen.getByText('Hold it for two seconds.')).toBeInTheDocument();

  fireEvent[down](button, key);
  act(() => vi.advanceTimersByTime(HOLD_MS + 200));
  expect(phone.leave).toHaveBeenCalledOnce();
  expect(button).not.toBeInTheDocument();
});
