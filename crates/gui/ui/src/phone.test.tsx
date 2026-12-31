/** The app inside the Android app: `window.AudioNinjaAndroid` is there. */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { App } from './App';
import { DaemonProvider, inBrowser, loadConnection } from './api';
import { CONNECTION_STORAGE_KEY } from './api/connection';
import type { PhoneBridge } from './phone';
import { MockDaemon } from './test/mockDaemon';
import { addSources } from './test/sources';
import { readThemes } from './test/tokens';
import { setWidth } from './test/viewport';
import { ThemeProvider } from './theme/ThemeProvider';
import { download } from './views/room/download';

const STUDIO = { address: 'http://192.168.1.20:8080', token: 's3cret' };
const user = userEvent.setup();
let daemon: MockDaemon;
let phone: { [K in keyof PhoneBridge]: ReturnType<typeof vi.fn<PhoneBridge[K]>> };

beforeEach(() => {
  daemon = addSources(new MockDaemon());
  phone = {
    paint: vi.fn(),
    save: vi.fn(),
    openReleasePage: vi.fn(() => true),
    licences: vi.fn(() => 'MIT, and more'),
  };
  vi.stubGlobal('AudioNinjaAndroid', phone);
  window.localStorage.clear();
  window.location.hash = '';
  setWidth(390);
});
afterEach(() => {
  vi.unstubAllGlobals();
  document.documentElement.removeAttribute('data-theme');
});

function open(connection = loadConnection(window.localStorage)) {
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
  expect(loadConnection(window.localStorage)).toEqual(STUDIO);
});

it('shows the daemon on top of Now playing, and no computer of its own in the picker', async () => {
  window.localStorage.setItem(CONNECTION_STORAGE_KEY, JSON.stringify(STUDIO));
  open();
  await user.click(
    await screen.findByRole('link', { name: '192.168.1.20, connected. Choose a daemon' }),
  );
  const list = await screen.findByRole('list', { name: 'Your daemons' });
  expect(within(list).getAllByRole('listitem')).toHaveLength(1);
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
