import { act, render, screen, waitFor } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../api';
import type { Schemas } from '../api';
import { MockDaemon } from '../test/mockDaemon';
import { UpdatesSection } from '../views/settings/UpdatesSection';
import { UpdateNotice } from './UpdateNotice';

const PAGE = 'https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v0.3.0';
const latest = { version: '0.3.0', page: PAGE, published_at: null, test_version: false };
const newer: Partial<Schemas['Updates']> = {
  available: true,
  latest,
  guidance: 'Download the package.',
  command: 'sudo apt install ./audio-ninja_0.3.0-1_amd64.deb',
  checked_at_ms: Date.UTC(2027, 0, 5, 12),
};

let daemon: MockDaemon;
const user = userEvent.setup();

beforeEach(() => {
  window.localStorage.clear();
  daemon = new MockDaemon();
});
afterEach(() => {
  vi.unstubAllGlobals();
});

async function open(what: 'notice' | 'section') {
  const { unmount } = render(
    <DaemonProvider store={daemon.store()}>
      {what === 'notice' ? <UpdateNotice /> : <UpdatesSection />}
    </DaemonProvider>,
  );
  await waitFor(() => {
    expect(daemon.open).toHaveLength(1);
  });
  return unmount;
}
const tell = (change: Partial<Schemas['Updates']>) => {
  act(() => {
    daemon.change('updates', change);
  });
};

describe('the notice', () => {
  it('shows once something newer is out, and leads to how to update', async () => {
    await open('notice');
    expect(screen.queryByRole('status')).toBeNull();
    // The newest release is the one they have.
    tell({ latest: { ...latest, version: '0.2.0' } });
    expect(screen.queryByRole('status')).toBeNull();

    tell(newer);
    expect(screen.getByRole('status')).toHaveTextContent('Audio Ninja 0.3.0 is out.');
    expect(screen.getByRole('link', { name: 'How to update' })).toHaveAttribute(
      'href',
      '#/settings/updates',
    );
  });

  it('stays away for a version that was put away, on this device', async () => {
    Object.assign(daemon.topics.updates, newer);
    const close = await open('notice');
    await user.click(await screen.findByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('status')).toBeNull();
    close();

    daemon.sockets.length = 0;
    await open('notice');
    tell({});
    expect(screen.queryByRole('status')).toBeNull();
    tell({ latest: { ...latest, version: '0.4.0' } });
    expect(screen.getByRole('status')).toHaveTextContent('0.4.0');
  });
});

describe('the settings', () => {
  it('say how to update, with a command and the page', async () => {
    Object.assign(daemon.topics.updates, newer);
    await open('section');
    expect(await screen.findByText('Audio Ninja 0.3.0 is out. You have 0.2.0.')).toBeVisible();
    expect(screen.getByText('Download the package.')).toBeVisible();
    expect(screen.getByText(/^sudo apt install/)).toBeVisible();
    expect(screen.getByRole('link', { name: 'Open the release page' })).toHaveAttribute(
      'href',
      PAGE,
    );
  });

  it('never link to anything but a web page', async () => {
    Object.assign(daemon.topics.updates, newer, {
      latest: { ...latest, page: 'javascript:alert(1)' },
    });
    await open('section');
    await screen.findByText(/is out/);
    expect(screen.queryByRole('link')).toBeNull();
  });

  it('are honest when nothing is known, nothing is released, or the check failed', async () => {
    await open('section');
    expect(await screen.findByText(/Nobody has looked for a newer version yet/)).toBeVisible();
    tell({ checked_at_ms: 1_800_000_000_000 });
    expect(screen.getByText(/There is no release to update to yet/)).toBeVisible();
    tell({ latest: { ...latest, version: '0.2.0' } });
    expect(screen.getByText(/Audio Ninja 0.2.0 is up to date/)).toBeVisible();
    tell({ error: 'GitHub can’t be reached' });
    expect(screen.getByText(/didn’t work. GitHub can’t be reached\./)).toBeVisible();
  });

  it('check now, and turn the daily check off', async () => {
    daemon.on('POST /updates/check', () => {
      daemon.change('updates', newer);
      return { body: daemon.topics.updates };
    });
    daemon.on('POST /updates', (body) => {
      daemon.change('updates', body as { automatic: boolean });
      return { body: daemon.topics.updates };
    });
    await open('section');
    await user.click(await screen.findByRole('button', { name: 'Check now' }));
    expect(await screen.findByText(/0.3.0 is out/)).toBeVisible();

    const daily = screen.getByRole('switch', { name: 'Look for a newer version once a day' });
    expect(daily).toBeChecked();
    await user.click(daily);
    await waitFor(() => {
      expect(daily).not.toBeChecked();
    });
  });

  it('leave the switch alone when the daemon was started without the check', async () => {
    Object.assign(daemon.topics.updates, { automatic: false, automatic_allowed: false });
    await open('section');
    expect(await screen.findByRole('switch')).toBeDisabled();
    expect(screen.getByText(/started with --no-update-check/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Check now' })).toBeEnabled();
  });

  it('open the page in the system’s browser from the desktop window', async () => {
    const invoke = vi.fn(() => Promise.resolve());
    vi.stubGlobal('__TAURI__', { core: { invoke } });
    Object.assign(daemon.topics.updates, newer);
    await open('section');
    await user.click(await screen.findByRole('link', { name: 'Open the release page' }));
    expect(invoke).toHaveBeenCalledWith('open_release_page', { url: PAGE });

    invoke.mockRejectedValueOnce('no browser');
    await user.click(screen.getByRole('link', { name: 'Open the release page' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(PAGE);
  });
});
