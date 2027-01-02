import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { App } from './App';
import { CONNECTION_STORAGE_KEY, LOCAL_DAEMON } from './api/connection';
import { DaemonProvider } from './api';
import type { DaemonConnection } from './api';
import { KNOWN_STORAGE_KEY } from './daemons/known';
import { FIRST_RUN_STORAGE_KEY } from './first-run/seen';
import { FLAT } from './sound/settings';
import { MockDaemon } from './test/mockDaemon';
import { addSources } from './test/sources';
import { setWidth } from './test/viewport';
import { ThemeProvider } from './theme/ThemeProvider';

const STUDIO = { address: 'http://192.168.1.20:8080', token: 's3cret' };
const VIEWS = ['Now playing', 'Sources', 'Room', 'Sound', 'Calibrate', 'Health', 'Settings'];

let daemon: MockDaemon;
const user = userEvent.setup();

beforeEach(() => {
  daemon = addSources(new MockDaemon());
  window.localStorage.clear();
  window.location.hash = '';
});
afterEach(() => {
  document.documentElement.removeAttribute('data-theme');
});

async function open(hash = '', connection: Partial<DaemonConnection> = {}) {
  window.location.hash = hash;
  const store = daemon.store(connection);
  render(
    <ThemeProvider>
      <DaemonProvider store={store}>
        <App />
      </DaemonProvider>
    </ThemeProvider>,
  );
  await waitFor(() => {
    expect(store.getState().connection.phase).not.toMatch(/stopped|connecting/);
  });
  return store;
}

function play(file = '/music/Tidal Lines.flac') {
  daemon.topics.transport = {
    ...daemon.topics.transport,
    file,
    transport_state: 'Playing',
  };
  daemon.topics.position = {
    ...daemon.topics.position,
    position: 92 * 48_000,
    total_samples: 245 * 48_000,
    transport_state: 'Playing',
  };
}

const nav = () => screen.getByRole('navigation', { name: 'Views' });
const links = () =>
  within(nav())
    .getAllByRole('link')
    .map((a) => a.textContent);
const player = () => screen.queryByRole('region', { name: 'Player' });

describe('the shell at 1280 px', () => {
  it('has the rail with every view, the name and the daemon', async () => {
    await open();
    expect(within(nav()).getByText('Audio Ninja')).toBeInTheDocument();
    expect(links()).toEqual([...VIEWS, 'This computer, connected. Choose a daemon']);
    expect(within(nav()).getByRole('link', { name: 'Now playing' })).toHaveAttribute(
      'aria-current',
      'page',
    );
  });

  it('opens each view, with the mini player on all but Now playing', async () => {
    await open();
    expect(player()).not.toBeInTheDocument();
    for (const name of VIEWS.slice(1)) {
      await user.click(within(nav()).getByRole('link', { name }));
      expect(await screen.findByRole('heading', { level: 1, name })).toBeInTheDocument();
      expect(document.title).toBe(`${name} · Audio Ninja`);
      expect(player()).toBeInTheDocument();
      expect(within(nav()).getByRole('link', { current: 'page' })).toHaveTextContent(name);
    }
  });

  it('shows what is playing in the mini player, and drives it', async () => {
    play();
    await open('#/sources');
    const bar = within(player() as HTMLElement);
    expect(bar.getByText('Tidal Lines')).toBeInTheDocument();
    expect(bar.getByText('1:32 / 4:05')).toBeInTheDocument();
    expect(bar.getByRole('progressbar', { name: 'Position' })).toHaveAttribute(
      'aria-valuetext',
      '1:32 of 4:05',
    );
    expect(screen.getByRole('status')).toHaveTextContent('Now playing: Tidal Lines');
    await user.click(bar.getByRole('button', { name: 'Pause' }));
    expect(await bar.findByRole('button', { name: 'Play' })).toBeEnabled();
    expect(daemon.requests).toContain('POST /transport/pause');
    await user.click(bar.getByRole('button', { name: 'Stop' }));
    await waitFor(() => {
      expect(bar.getByRole('button', { name: 'Stop' })).toBeDisabled();
    });
    expect(daemon.requests).toContain('POST /transport/stop');
  });

  it('says why play did not work', async () => {
    play();
    daemon.topics.transport.transport_state = 'Paused';
    daemon.on('POST /transport/play', () => ({ status: 409, body: { error: 'no output' } }));
    await open('#/sources');
    await user.click(screen.getByRole('button', { name: 'Play' }));
    expect(await screen.findByRole('alert')).toHaveTextContent("Couldn't play: no output");
    await user.click(screen.getByRole('button', { name: 'Dismiss' }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('changes the volume and leaves the other processing alone', async () => {
    daemon.topics.config.processing = {
      ...daemon.topics.config.processing,
      loudness: 'streaming_music',
      binaural: true,
      spread: 'fill',
    };
    await open('#/sources');
    const slider = screen.getByRole('slider', { name: 'Volume' });
    expect(slider).toHaveAttribute('aria-valuetext', '0 dB');
    act(() => {
      setRange(slider, '-14');
      setRange(slider, '-20');
      setRange(slider, '-60');
    });
    expect(slider).toHaveAttribute('aria-valuetext', 'Silent');
    await waitFor(() => {
      expect(daemon.topics.config.processing).toEqual({
        loudness: 'streaming_music',
        drc: null,
        headroom_db: 3,
        binaural: true,
        ears: 'measured',
        volume_db: -80,
        spread: 'fill',
        tone: FLAT,
      });
    });
    // The first and the last: the one in between was overtaken.
    expect(daemon.requests.filter((r) => r === 'POST /processing')).toHaveLength(2);
  });

  it('plays the queue when nothing is loaded', async () => {
    daemon.on('POST /queue/play', () => ({ body: {} }));
    daemon.topics.queue = {
      items: [{ id: '1', file: '/a.flac' }],
      current: null,
      current_index: null,
      shuffle: false,
      repeat: 'off',
    };
    await open('#/sources');
    expect(screen.getByText('Nothing playing')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Play' }));
    expect(daemon.requests).toContain('POST /queue/play');
  });
});

describe('the shell at 800 px', () => {
  it('collapses the rail to icons that keep their names', async () => {
    setWidth(800);
    play();
    await open('#/room');
    expect(within(nav()).queryByText('Audio Ninja')).not.toBeInTheDocument();
    for (const name of VIEWS) {
      const link = within(nav()).getByRole('link', { name });
      expect(link.querySelector('svg')).toBeInTheDocument();
    }
    expect(within(player() as HTMLElement).getByRole('slider', { name: 'Volume' })).toBeEnabled();
    expect(nav()).toHaveClass('rail--collapsed');
  });
});

describe('the shell at 375 px', () => {
  it('has tabs, with the rest and the daemon under More', async () => {
    setWidth(375);
    await open();
    expect(links()).toEqual(['Now playing', 'Sources', 'Room', 'More']);
    await user.click(within(nav()).getByRole('link', { name: 'More' }));
    const main = screen.getByRole('main');
    expect((await within(main).findAllByRole('link')).map((a) => a.textContent)).toEqual([
      'This computer, connected. Choose a daemon',
      'Sound',
      'Calibrate',
      'Health',
      'Settings',
    ]);
    await user.click(within(main).getByRole('link', { name: 'Health' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Health' })).toBeInTheDocument();
    expect(within(nav()).getByRole('link', { name: 'More' })).toHaveAttribute(
      'aria-current',
      'true',
    );
  });

  it('keeps the mini player to play and the title, above the tabs', async () => {
    setWidth(375);
    play();
    await open('#/room');
    const bar = player() as HTMLElement;
    expect(within(bar).getByRole('button', { name: 'Pause' })).toBeInTheDocument();
    expect(within(bar).getByText('Tidal Lines')).toBeInTheDocument();
    expect(within(bar).queryByRole('slider')).not.toBeInTheDocument();
    expect(bar.compareDocumentPosition(nav())).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('follows the window when it is resized', async () => {
    setWidth(375);
    await open('#/room');
    setWidth(1280);
    expect(links()).toHaveLength(8);
    expect(screen.getByRole('heading', { level: 1, name: 'Room' })).toBeInTheDocument();
  });
});

describe('the keyboard', () => {
  async function walk(steps: number) {
    const seen: string[] = [];
    for (let i = 0; i < steps; i++) {
      await user.tab();
      const at = document.activeElement as HTMLElement;
      seen.push(
        at.getAttribute('aria-label') ?? (at.textContent || (at as HTMLInputElement).value),
      );
    }
    return seen;
  }

  it('reaches everything in visual order on a computer', async () => {
    play();
    await open('#/settings');
    await screen.findByRole('textbox', { name: 'Largest file' });
    expect(await walk(24)).toEqual([
      'Skip to content',
      ...VIEWS,
      'This computer, connected. Choose a daemon',
      'Add a daemon',
      'system',
      'Look again',
      // The music library: a folder to add, whether files may be sent, for how long, how large.
      '',
      'on',
      'After 7 daysAfter 30 daysAfter 90 daysOnly when space runs out',
      '500 MB',
      '5000 MB',
      'Set up the speakers again',
      // Updates: once now, and once a day.
      'Check now',
      'on',
      'Pause',
      'Stop',
      'Tidal LinesFLAC file',
      '0',
    ]);
  });

  it('reaches the content, then the player, then the tabs on a phone', async () => {
    setWidth(375);
    play();
    await open('#/more');
    expect(await walk(12)).toEqual([
      'Skip to content',
      'This computer, connected. Choose a daemon',
      'Sound',
      'Calibrate',
      'Health',
      'Settings',
      'Pause',
      'Tidal LinesFLAC file',
      'Now playing',
      'Sources',
      'Room',
      'More',
    ]);
  });

  it('opens views, skips to the content and keeps its place', async () => {
    await open();
    await user.tab();
    await user.tab();
    await user.tab();
    await user.keyboard('{Enter}');
    expect(await screen.findByRole('heading', { level: 1, name: 'Sources' })).toBeInTheDocument();
    expect(within(nav()).getByRole('link', { name: 'Sources' })).toHaveFocus();
    screen.getByRole('button', { name: 'Skip to content' }).focus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('main')).toHaveFocus();
  });

  it('plays and pauses with Space, unless a control has it', async () => {
    play();
    await open('#/room');
    const pauses = () => daemon.requests.filter((r) => r === 'POST /transport/pause').length;
    expect(await screen.findByRole('button', { name: 'Pause' })).toBeEnabled();
    await user.keyboard(' ');
    expect(pauses()).toBe(1);
    expect(await screen.findByRole('button', { name: 'Play' })).toBeEnabled();
    await user.keyboard(' ');
    expect(daemon.requests).toContain('POST /transport/play');
    // On a link it scrolls or does nothing, as in any page.
    await screen.findByRole('button', { name: 'Pause' });
    within(nav()).getByRole('link', { name: 'Health' }).focus();
    await user.keyboard(' ');
    expect(pauses()).toBe(1);
    act(() => {
      window.location.hash = '#/now-playing';
    });
    await screen.findByRole('heading', { level: 1, name: 'Tidal Lines' });
    act(() => {
      (document.activeElement as HTMLElement).blur();
    });
    await user.keyboard(' ');
    expect(pauses()).toBe(2);
  });

  it('is not lost when the link that was pressed goes away', async () => {
    await open();
    screen.getByRole('link', { name: 'Open Sources' }).focus();
    await user.keyboard('{Enter}');
    await screen.findByRole('heading', { level: 1, name: 'Sources' });
    expect(screen.getByRole('main')).toHaveFocus();
  });
});

describe('Now playing', () => {
  it('says when nothing is, and leads to Sources', async () => {
    await open();
    expect(screen.getByRole('heading', { name: 'Nothing playing' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Play' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('link', { name: 'Open Sources' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Sources' })).toBeInTheDocument();
  });

  it('has the basic controls', async () => {
    play();
    await open();
    expect(screen.getByRole('heading', { level: 1, name: 'Tidal Lines' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Pause' }));
    expect(await screen.findByRole('button', { name: 'Play' })).toBeInTheDocument();
    expect(screen.getByRole('slider', { name: 'Volume' })).toBeInTheDocument();
  });
});

describe('when the daemon is away', () => {
  it('says so on every view, keeps the controls off, and tries again when asked', async () => {
    play();
    daemon.up = false;
    await open('#/sources');
    expect(screen.getByRole('alert')).toHaveTextContent(
      "Can't reach the daemon at 127.0.0.1:8080. Trying again. Is audio-ninja-daemon running?",
    );
    expect(screen.getByRole('button', { name: 'Play' })).toBeDisabled();
    expect(screen.getByRole('slider', { name: 'Volume' })).toBeDisabled();
    expect(
      within(nav()).getByRole('link', { name: /This computer, not connected/ }),
    ).toBeInTheDocument();

    daemon.up = true;
    await user.click(screen.getByRole('button', { name: 'Try now' }));
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });
    expect(await screen.findByRole('button', { name: 'Pause' })).toBeEnabled();
  });
});

describe('pairing', () => {
  it('asks for the code when the daemon wants one, and carries on with it', async () => {
    daemon.token = 's3cret';
    const store = await open('#/room', { address: STUDIO.address });
    expect(screen.getByRole('heading', { name: 'Connect to your speakers' })).toBeInTheDocument();
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('192.168.1.20 needs its code.');
    expect(screen.getByRole('textbox', { name: 'Address' })).toHaveValue('192.168.1.20');
    const code = screen.getByRole('textbox', { name: 'Code' });
    expect(code).toHaveFocus();

    await user.type(code, 'wrong{Enter}');
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent("192.168.1.20 didn't accept that code.");
    });
    expect(code).toBeInvalid();
    expect(store.daemon.token).toBeNull();

    await user.clear(code);
    await user.type(code, ' s3cret {Enter}');
    expect(await screen.findByRole('navigation')).toBeInTheDocument();
    expect(store.daemon).toEqual(STUDIO);
    expect(JSON.parse(window.localStorage.getItem(CONNECTION_STORAGE_KEY) ?? '')).toEqual(STUDIO);
  });

  it('adds a daemon without leaving the one in use until it answers', async () => {
    const store = await open('#/settings');
    await user.click(screen.getByRole('link', { name: 'Add a daemon' }));
    const address = await screen.findByRole('textbox', { name: 'Address' });
    expect(address).toHaveFocus();

    await user.type(address, 'not an address{Enter}');
    expect(screen.getByRole('alert')).toHaveTextContent("That isn't an address.");

    daemon.up = false;
    await user.clear(address);
    await user.type(address, '192.168.1.20{Enter}');
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Nothing answered at 192.168.1.20.');
    });
    expect(store.daemon).toEqual(LOCAL_DAEMON);
    expect(store.getState().connection.phase).toBe('live');

    daemon.up = true;
    await user.click(screen.getByRole('button', { name: 'Connect' }));
    expect(await screen.findByRole('navigation')).toBeInTheDocument();
    expect(store.daemon.address).toBe(STUDIO.address);
    expect(window.location.hash).toBe('#/now-playing');
  });

  it('can be cancelled', async () => {
    await open('#/connect');
    expect(screen.queryByRole('list', { name: 'Your daemons' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('link', { name: 'Cancel' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Settings' })).toBeInTheDocument();
  });

  it('offers the other daemons while one wants its code', async () => {
    window.localStorage.setItem(KNOWN_STORAGE_KEY, JSON.stringify([STUDIO]));
    daemon.token = 's3cret';
    const store = await open('', { address: 'http://10.0.0.5:8080' });
    await user.click(screen.getByRole('button', { name: 'Use 192.168.1.20' }));
    expect(await screen.findByRole('navigation')).toBeInTheDocument();
    expect(store.daemon).toEqual(STUDIO);
  });
});

describe('Settings', () => {
  it('opens at the daemon picker from the status dot, switches and forgets', async () => {
    window.localStorage.setItem(KNOWN_STORAGE_KEY, JSON.stringify([STUDIO]));
    const store = await open('#/room');
    await user.click(within(nav()).getByRole('link', { name: /Choose a daemon/ }));
    expect(await screen.findByRole('heading', { name: 'Daemons' })).toHaveFocus();
    const list = screen.getByRole('list', { name: 'Your daemons' });
    const rows = () =>
      within(list)
        .getAllByRole('listitem')
        .map((li) => li.textContent);
    expect(rows()).toEqual(['This computerConnected', '192.168.1.20Not in useUseForget']);

    await user.click(within(list).getByRole('button', { name: 'Use 192.168.1.20' }));
    expect(store.daemon).toEqual(STUDIO);
    await waitFor(() => {
      expect(rows()).toEqual(['This computer127.0.0.1Use', '192.168.1.20Connected']);
    });
    await user.click(within(list).getByRole('button', { name: 'Use This computer' }));
    await user.click(within(list).getByRole('button', { name: 'Forget 192.168.1.20' }));
    expect(rows()).toEqual(['This computerConnected']);
    expect(window.localStorage.getItem(KNOWN_STORAGE_KEY)).not.toContain('s3cret');
  });

  it('switches the theme', async () => {
    await open('#/settings');
    expect(screen.getByRole('radio', { name: 'System' })).toBeChecked();
    await user.click(screen.getByRole('radio', { name: 'Dark' }));
    expect(document.documentElement).toHaveAttribute('data-theme', 'dark');
    await user.keyboard('{ArrowLeft}');
    expect(document.documentElement).toHaveAttribute('data-theme', 'light');
    await user.click(screen.getByRole('radio', { name: 'System' }));
    expect(document.documentElement).not.toHaveAttribute('data-theme');
  });
});

describe('the first setup', () => {
  const skipped = { connected: true, skipped: ['http://127.0.0.1:8080'] };

  it('opens by itself when the daemon has no speakers yet', async () => {
    daemon.layout = null;
    await open();
    expect(
      await screen.findByRole('heading', { name: 'Where should the sound come out?' }),
    ).toBeInTheDocument();
    expect(window.location.hash).toBe('#/first-run/speakers');
    await user.click(screen.getByRole('link', { name: 'Skip setup' }));
    expect(await screen.findByRole('navigation', { name: 'Views' })).toBeInTheDocument();
    expect(JSON.parse(window.localStorage.getItem(FIRST_RUN_STORAGE_KEY) ?? '')).toEqual(skipped);
  });

  it('stays away once skipped, and from other views', async () => {
    daemon.layout = null;
    window.localStorage.setItem(FIRST_RUN_STORAGE_KEY, JSON.stringify(skipped));
    const store = await open();
    await waitFor(() => {
      expect(store.getState().layout).toBeNull();
    });
    expect(nav()).toBeInTheDocument();
    window.localStorage.clear();
    act(() => {
      window.location.hash = '#/room';
    });
    expect(await screen.findByRole('heading', { level: 1, name: 'Room' })).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'No speakers yet' })).toBeInTheDocument();
  });

  it('starts with finding a daemon where none has ever answered', async () => {
    daemon.up = false;
    const store = await open();
    expect(
      await screen.findByRole('heading', { name: 'Connect to your speakers' }),
    ).toBeInTheDocument();
    expect(screen.getByText('1 Connect')).toHaveAttribute('aria-current', 'step');
    expect(screen.getByText(/Nothing answers on this computer/)).toBeInTheDocument();
    // Someone starts it, and has set it up before: straight into the app.
    daemon.up = true;
    act(() => {
      store.retryNow();
    });
    expect(await screen.findByRole('navigation', { name: 'Views' })).toBeInTheDocument();
    expect(window.location.hash).toBe('#/now-playing');
  });

  it('is not for a daemon that is only off now', async () => {
    window.localStorage.setItem(FIRST_RUN_STORAGE_KEY, JSON.stringify({ connected: true }));
    daemon.up = false;
    await open();
    expect(screen.getByRole('alert')).toHaveTextContent("Can't reach the daemon");
    expect(nav()).toBeInTheDocument();
  });
});

/** What a drag does: React reads the value through the native setter. */
function setRange(slider: HTMLElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  setter?.call(slider, value);
  slider.dispatchEvent(new Event('input', { bubbles: true }));
}
