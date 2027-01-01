/** The app inside the Android app: `window.AudioNinjaAndroid` is there. */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { App } from './App';
import { DaemonProvider, inBrowser, loadConnection } from './api';
import { CONNECTION_STORAGE_KEY } from './api/connection';
import type { PhoneBridge } from './phone';
import { writePairingCode } from './daemons/pairingCode';
import { daemonStorage } from './storage';
import { MockDaemon } from './test/mockDaemon';
import { addSources } from './test/sources';
import { readThemes } from './test/tokens';
import { setWidth } from './test/viewport';
import { ThemeProvider } from './theme/ThemeProvider';
import { download } from './views/room/download';

const STUDIO = { address: 'http://192.168.1.20:8080', token: 's3cret' };
const user = userEvent.setup();
let daemon: MockDaemon;
/** What Android encrypts. */
let kept: Record<string, string>;
/** What the camera sees: `scanner.ts` runs in the tests in a browser and on a phone. */
const camera = {
  sees: (() => {}) as (text: string) => void,
  fails: (() => {}) as (problem: 'refused' | 'no-camera') => void,
  stop: vi.fn(),
};
vi.mock('./daemons/scanner', () => ({
  startScanner: (_: unknown, onText: typeof camera.sees, onProblem: typeof camera.fails) => {
    camera.sees = onText;
    camera.fails = onProblem;
    return camera.stop;
  },
}));
let phone: { [K in keyof PhoneBridge]: ReturnType<typeof vi.fn<PhoneBridge[K]>> };

beforeEach(() => {
  daemon = addSources(new MockDaemon());
  phone = {
    paint: vi.fn(),
    save: vi.fn(),
    openReleasePage: vi.fn(() => true),
    licences: vi.fn(() => 'MIT, and more'),
    keep: vi.fn((name, text) => {
      kept[name] = text;
      return true;
    }),
    recall: vi.fn((name) => kept[name] ?? ''),
    network: vi.fn(() => 'ok'),
    allowNetwork: vi.fn(),
    openSettings: vi.fn(),
    found: vi.fn(() => '[]'),
    playHere: vi.fn(),
    stopHere: vi.fn(),
    stay: vi.fn(),
    leave: vi.fn(),
    staying: vi.fn(() => '{"on":false}'),
    allowInTheDark: vi.fn(),
    allowOpening: vi.fn(),
    speaker: vi.fn(() => '{"state":"off"}'),
    listen: vi.fn(),
    stopListening: vi.fn(),
    microphone: vi.fn(() => '{"state":"off","id":"phone-1","ended":0}'),
  };
  kept = {};
  camera.stop.mockClear();
  vi.stubGlobal('AudioNinjaAndroid', phone);
  window.localStorage.clear();
  window.location.hash = '';
  setWidth(390);
});
afterEach(() => {
  vi.unstubAllGlobals();
  document.documentElement.removeAttribute('data-theme');
});

function open(connection = loadConnection(daemonStorage())) {
  const store = daemon.store(connection);
  render(
    <ThemeProvider>
      <DaemonProvider store={store}>
        <App />
      </DaemonProvider>
    </ThemeProvider>,
  );
  return store;
}

it('has no daemon until one is chosen, and asks nobody', async () => {
  daemon.token = STUDIO.token;
  expect(inBrowser()).toBe(false);
  const store = open();
  expect(store.chosen).toBe(false);
  expect(store.getState().connection.phase).toBe('stopped');
  expect(screen.getByRole('heading', { name: 'Connect to your speakers' })).toBeInTheDocument();
  expect(screen.getByText(/on the same Wi-Fi/)).toBeInTheDocument();
  expect(screen.queryByText(/this computer/i)).not.toBeInTheDocument();
  expect(screen.queryByRole('link', { name: 'Skip setup' })).not.toBeInTheDocument();

  await user.type(screen.getByRole('textbox', { name: 'Address' }), '192.168.1.20');
  await user.type(screen.getByRole('textbox', { name: 'Code' }), 's3cret{Enter}');
  expect(await screen.findByRole('navigation', { name: 'Views' })).toBeInTheDocument();
  expect(store.daemon).toEqual(STUDIO);
  expect(loadConnection(daemonStorage())).toEqual(STUDIO);
  // Nothing where someone could read it.
  expect(JSON.stringify({ ...window.localStorage })).not.toContain(STUDIO.token);
});

it('shows the daemon on top of Now playing, and no computer of its own in the picker', async () => {
  kept[CONNECTION_STORAGE_KEY] = JSON.stringify(STUDIO);
  open();
  await user.click(
    await screen.findByRole('link', { name: '192.168.1.20, connected. Choose a daemon' }),
  );
  const list = await screen.findByRole('list', { name: 'Your daemons' });
  expect(within(list).getAllByRole('listitem')).toHaveLength(1);
});

it('lets go of the daemon while another app is in front, unless it asks for the code', async () => {
  const show = (visible: boolean) => {
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(visible ? 'visible' : 'hidden');
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
  };
  kept[CONNECTION_STORAGE_KEY] = JSON.stringify(STUDIO);
  const store = open();
  const phase = () => store.getState().connection.phase;
  await waitFor(() => {
    expect(phase()).toBe('live');
  });
  show(false);
  expect(phase()).toBe('stopped');
  show(true);
  await waitFor(() => {
    expect(phase()).toBe('live');
  });

  daemon.token = 'another';
  act(() => {
    store.connect(STUDIO);
  });
  await waitFor(() => {
    expect(phase()).toBe('unauthorized');
  });
  show(false);
  expect(phase()).toBe('unauthorized');
  vi.restoreAllMocks();
});

it('moves the codes of the first test builds into Android’s keeping', () => {
  window.localStorage.setItem(CONNECTION_STORAGE_KEY, JSON.stringify(STUDIO));
  expect(open().daemon).toEqual(STUDIO);
  expect(window.localStorage.getItem(CONNECTION_STORAGE_KEY)).toBeNull();
  expect(kept[CONNECTION_STORAGE_KEY]).toContain(STUDIO.token);
});

const scan = async () => {
  await user.click(screen.getByRole('button', { name: 'Scan the code' }));
  expect(screen.getByRole('heading', { name: 'Scan the code' })).toHaveFocus();
};

it('connects with the code it scans, at the address that answers', async () => {
  daemon.token = STUDIO.token;
  const store = open();
  const { check } = store;
  vi.spyOn(store, 'check').mockImplementation((connection, signal) =>
    connection.address === STUDIO.address
      ? check.call(store, connection, signal)
      : new Promise((_, reject) => {
          signal?.addEventListener('abort', () => {
            reject(new Error('stopped'));
          });
        }),
  );
  await scan();
  act(() => {
    camera.sees('https://example.com');
  });
  expect(screen.getByRole('status')).toHaveTextContent('That is another code.');
  expect(camera.stop).not.toHaveBeenCalled();
  act(() => {
    camera.sees(
      writePairingCode({
        addresses: ['http://10.0.0.5:8080', STUDIO.address],
        token: STUDIO.token,
      }),
    );
  });
  expect(camera.stop).toHaveBeenCalled();
  expect(await screen.findByRole('navigation', { name: 'Views' })).toBeInTheDocument();
  expect(store.daemon).toEqual(STUDIO);
});

it('says why a scanned code doesn’t work', async () => {
  daemon.token = 'newer';
  open();
  await scan();
  act(() => {
    camera.sees(writePairingCode({ addresses: [STUDIO.address], token: STUDIO.token }));
  });
  expect(await screen.findByRole('alert')).toHaveTextContent(
    'The code of 192.168.1.20 has changed.',
  );
  daemon.up = false;
  await scan();
  act(() => {
    camera.sees(writePairingCode({ addresses: [STUDIO.address], token: 'newer' }));
  });
  expect(await screen.findByRole('alert')).toHaveTextContent('on the same Wi-Fi');
});

it('closes the camera with the button and with Android’s back button', async () => {
  open();
  await scan();
  await user.click(screen.getByRole('button', { name: 'Type it instead' }));
  expect(await screen.findByRole('textbox', { name: 'Address' })).toBeInTheDocument();
  expect(camera.stop).toHaveBeenCalledOnce();
  await scan();
  act(() => {
    window.history.back();
  });
  expect(await screen.findByRole('textbox', { name: 'Address' })).toBeInTheDocument();
});

it('leads to Android’s settings when it may not use the camera', async () => {
  open();
  await scan();
  act(() => {
    camera.fails('refused');
  });
  expect(screen.getByRole('alert')).toHaveTextContent('may not use the camera');
  await user.click(screen.getByRole('button', { name: 'Open Android’s settings' }));
  expect(phone.openSettings).toHaveBeenCalled();
});

it('lists the daemons it finds, and asks only for a code it doesn’t have', async () => {
  daemon.token = STUDIO.token;
  phone.found.mockReturnValue(
    JSON.stringify([
      { name: 'studio', address: STUDIO.address },
      { name: 'attic', address: 'http://192.168.1.30:8080' },
      { name: 'odd', address: 'javascript:alert(1)' },
    ]),
  );
  kept['audio-ninja.daemons'] = JSON.stringify([STUDIO]);
  const store = open();
  const list = within(await screen.findByRole('region', { name: 'On this Wi-Fi' }));
  expect(list.getAllByRole('listitem')).toHaveLength(2);
  await user.click(list.getByRole('button', { name: 'Connect to attic' }));
  expect(screen.getByRole('textbox', { name: 'Address' })).toHaveValue('192.168.1.30');
  expect(screen.getByRole('textbox', { name: 'Code' })).toHaveFocus();
  await user.click(list.getByRole('button', { name: 'Connect to studio' }));
  expect(await screen.findByRole('navigation', { name: 'Views' })).toBeInTheDocument();
  expect(store.daemon).toEqual(STUDIO);
});

it('says when the phone keeps it off the network', async () => {
  phone.network.mockReturnValue('blocked');
  open();
  expect(phone.allowNetwork).toHaveBeenCalledOnce();
  expect(screen.getByText(/Allow it in Android’s settings/)).toBeInTheDocument();
  expect(phone.found).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'Open Android’s settings' }));
  expect(phone.openSettings).toHaveBeenCalled();

  phone.network.mockReturnValue('offline');
  expect(await screen.findByText(/isn't on Wi-Fi/, {}, { timeout: 3000 })).toBeInTheDocument();
  await user.type(screen.getByRole('textbox', { name: 'Address' }), '192.168.1.20');
  daemon.up = false;
  await user.click(screen.getByRole('button', { name: 'Connect' }));
  expect(await screen.findByRole('alert')).toHaveTextContent("This phone isn't on Wi-Fi.");
});

it('gives the bars of the system the colours of the app', async () => {
  window.location.hash = '#/settings';
  open(STUDIO);
  await waitFor(() => {
    expect(phone.paint).toHaveBeenLastCalledWith(expect.any(String), false);
  });
  await user.click(screen.getByRole('radio', { name: 'Dark' }));
  expect(phone.paint).toHaveBeenLastCalledWith(expect.any(String), true);
});

it('shows the licences when asked', async () => {
  window.location.hash = '#/settings';
  open(STUDIO);
  await user.click(await screen.findByRole('button', { name: /^Licences/ }));
  expect(screen.getByLabelText('Licences')).toHaveTextContent('MIT, and more');
});

it('lets Android save files', () => {
  download('room.yml', 'a: 1\n', 'application/yaml');
  expect(phone.save).toHaveBeenCalledWith('room.yml', 'application/yaml', 'a: 1\n');
});

it('opens a release page in the phone’s browser', async () => {
  daemon.topics.updates = {
    ...daemon.topics.updates,
    available: true,
    latest: {
      version: '9.0.0',
      page: 'https://github.com/x/releases/tag/v9.0.0',
      published_at: null,
      test_version: false,
    },
  };
  window.location.hash = '#/settings/updates';
  open(STUDIO);
  await user.click(await screen.findByRole('link', { name: 'Open the release page' }));
  expect(phone.openReleasePage).toHaveBeenCalledWith('https://github.com/x/releases/tag/v9.0.0');
});

it('starts on the ground of the app, before the app shows', () => {
  const ground = (values: string) =>
    /name="ground">(#\w+)</.exec(
      readFileSync(
        resolve(
          import.meta.dirname,
          `../../../android/gen/android/app/src/main/res/${values}/colors.xml`,
        ),
        'utf8',
      ),
    )?.[1];
  const { light, dark } = readThemes();
  expect([ground('values'), ground('values-night')]).toEqual([light.ground, dark.ground]);
});
