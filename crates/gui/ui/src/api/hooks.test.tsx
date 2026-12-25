import { act, render, screen, waitFor } from '@testing-library/react';
import { StrictMode } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { MockDaemon } from '../test/mockDaemon';
import { DaemonProvider } from './DaemonProvider';
import { useDaemonState, useMeters } from './hooks';

const File = ({ onRender }: { onRender: () => void }) => {
  const file = useDaemonState((s) => s.transport?.file);
  onRender();
  return <p>{file ?? 'nothing'}</p>;
};

describe('daemon hooks', () => {
  it('follow the daemon, and render only for the part they pick', async () => {
    const daemon = new MockDaemon();
    daemon.topics.transport.file = 'a.flac';
    const onRender = vi.fn();
    const { unmount } = render(
      <DaemonProvider store={daemon.store()}>
        <File onRender={onRender} />
      </DaemonProvider>,
    );
    await screen.findByText('a.flac');
    onRender.mockClear();
    act(() => {
      daemon.change('position', { position: 1 });
      daemon.change('transport', { underruns: 3 });
    });
    expect(onRender).not.toHaveBeenCalled();
    act(() => {
      daemon.change('transport', { file: 'b.flac' });
    });
    expect(screen.getByText('b.flac')).toBeInTheDocument();
    unmount();
    expect(daemon.open).toHaveLength(0);
  });

  it('take meters while mounted and active, also in strict mode', async () => {
    const daemon = new MockDaemon();
    const Meter = ({ active }: { active: boolean }) => (
      <p>{useMeters(active)?.output_db_left ?? 'off'}</p>
    );
    const store = daemon.store();
    const view = (active: boolean) => (
      <StrictMode>
        <DaemonProvider store={store}>
          <Meter active={active} />
        </DaemonProvider>
      </StrictMode>
    );
    const { rerender } = render(view(true));
    await waitFor(() => {
      expect(daemon.open[0]?.topics.has('meters')).toBe(true);
    });
    act(() => {
      daemon.change('meters', { output_db_left: -7 });
    });
    expect(screen.getByText('-7')).toBeInTheDocument();
    rerender(view(false));
    expect(screen.getByText('off')).toBeInTheDocument();
    expect(daemon.open[0]?.topics.has('meters')).toBe(false);
  });

  it('retry at once when the network comes back', async () => {
    const daemon = new MockDaemon();
    daemon.up = false;
    const store = daemon.store();
    render(<DaemonProvider store={store}>{null}</DaemonProvider>);
    await waitFor(() => {
      expect(store.getState().connection.phase).toBe('retrying');
    });
    daemon.up = true;
    act(() => {
      window.dispatchEvent(new Event('online'));
    });
    await waitFor(
      () => {
        expect(store.getState().connection.phase).toBe('live');
      },
      { timeout: 500 },
    );
  });

  it('say what is missing outside a provider', () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    expect(() => render(<File onRender={() => undefined} />)).toThrow('<DaemonProvider>');
    error.mockRestore();
  });
});
