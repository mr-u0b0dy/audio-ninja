import { act, render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { DaemonProvider } from './api';
import { App } from './App';
import { MockDaemon } from './test/mockDaemon';

function renderApp(daemon = new MockDaemon()) {
  render(
    <DaemonProvider store={daemon.store()}>
      <App />
    </DaemonProvider>,
  );
  return daemon;
}

describe('App scaffold', () => {
  it('names the app and shows the colour key with text labels', () => {
    renderApp();
    expect(screen.getByRole('heading', { level: 1, name: 'Audio Ninja' })).toBeInTheDocument();
    const key = screen.getByRole('list', { name: 'Colour key' });
    expect(
      within(key)
        .getAllByRole('listitem')
        .map((li) => li.textContent),
    ).toEqual(['Live sound', 'Height', 'Subwoofer (LFE)', 'Stereo zone']);
  });

  it('says what the daemon is doing, live', async () => {
    const daemon = renderApp();
    const line = screen.getByRole('status');
    expect(line).toHaveTextContent('Connecting to the daemon at 127.0.0.1:8080.');
    await screen.findByText(
      /Connected to the daemon at 127.0.0.1:8080 \(version 0.1.0\). Stopped./,
    );
    act(() => {
      daemon.change('transport', { transport_state: 'Playing' });
    });
    expect(line).toHaveTextContent('Playing.');
  });

  it('says when the daemon is off or wants its code', async () => {
    const off = new MockDaemon();
    off.up = false;
    renderApp(off);
    await screen.findByText("Can't reach the daemon at 127.0.0.1:8080. Trying again.");

    const locked = new MockDaemon();
    locked.token = 's3cret';
    renderApp(locked);
    await screen.findByText('The daemon at 127.0.0.1:8080 needs its code.');
  });
});
