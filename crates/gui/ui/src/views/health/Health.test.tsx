import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import { mockHealth, openSink, stats } from '../../test/health';
import { MockDaemon } from '../../test/mockDaemon';
import { MockRoom, hdmi, sink, speakers } from '../../test/room';
import { setWidth } from '../../test/viewport';
import { Health } from '../Health';
import * as download from '../room/download';

let daemon: MockDaemon;
let room: MockRoom;
let now: ReturnType<typeof mockHealth>;
const user = userEvent.setup();

beforeEach(() => {
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  now = mockHealth(daemon);
  daemon.layout = { name: '2.1', based_on: '2.1', speakers: speakers('FL', 'FR', 'LFE') };
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function play() {
  daemon.topics.transport = { ...daemon.topics.transport, transport_state: 'Playing' };
  now.active = [openSink(hdmi.id, { timeline_error_ms: 0.4 })];
}

function open() {
  const store = daemon.store();
  render(
    <DaemonProvider store={store}>
      <Health />
    </DaemonProvider>,
  );
  return store;
}
const row = (name: RegExp) => screen.findByRole('row', { name });
/** The first: the table has a column of the same name. */
const tile = (title: string) => screen.getAllByText(title)[0]?.parentElement as HTMLElement;

describe('Health', () => {
  it('has a line about everything, the numbers and a row per output', async () => {
    play();
    open();
    expect(await row(/HDMI/)).toHaveTextContent(
      'This computer · HDMIFL, FR, LFE21 ms0.4 ms0In syncDetails',
    );
    expect(screen.getByText('Everything is in sync.')).toBeInTheDocument();
    expect(tile('Worst sync error')).toHaveTextContent('0.4 msTarget under 5 ms');
    expect(tile('Dropouts')).toHaveTextContent('0No output ran dry since it was opened');
    await waitFor(() => {
      expect(tile('Daemon')).toHaveTextContent('4.2% CPU38 MB · up 3 days');
    });
    // The daemon only guesses these, so they aren't shown.
    expect(screen.queryByText('Network')).not.toBeInTheDocument();
    expect(daemon.requests).not.toContain('GET /stats/network');
  });

  it('shows what taking noise out of an input costs, only while that is on', async () => {
    play();
    const live = {
      device: 'USB Mic',
      backlog_ms: 30,
      overruns: 0,
      underflows: 0,
      slipped_frames: 0,
      error: null,
      noise_reduction: { level: 'strong' as const, added_ms: 39.98, processor_percent: 7.2 },
    };
    daemon.topics.transport = { ...daemon.topics.transport, live };
    daemon.on('GET /transport/playback-status', () => ({ body: daemon.topics.transport }));
    open();
    await row(/HDMI/);
    await waitFor(() => {
      expect(tile('Noise reduction')).toHaveTextContent('7.2% CPUUSB Mic · adds 40 ms');
    });
    act(() => {
      daemon.change('transport', { live: { ...live, noise_reduction: null } });
    });
    await waitFor(() => {
      expect(screen.queryByText('Noise reduction')).not.toBeInTheDocument();
    });
  });

  it('shows no numbers while nothing plays', async () => {
    open();
    expect(await row(/HDMI/)).toHaveTextContent('———Ready');
    expect(tile('Worst sync error')).toHaveTextContent('—Measured while something plays');
    expect(tile('Dropouts')).toHaveTextContent('—Counted while something plays');
  });

  it('says so where the daemon cannot measure itself', async () => {
    now.stats = stats({ cpu_percent: 0, memory_mb: 0 });
    open();
    await row(/HDMI/);
    await waitFor(() => {
      expect(tile('Daemon')).toHaveTextContent(
        '—CPU use isn’t measured on this system · up 3 days',
      );
    });
  });

  it('marks what needs attention, with the way to fix it', async () => {
    const den = sink('snapcast:den', 'snapcast', 'den-pi (Snapcast, not connected)', 1);
    room.sinks = [hdmi, den];
    daemon.topics.speakers = {
      ...daemon.topics.speakers,
      routing_mode: 'manual',
      routes: ['FL', 'FR', 'LFE'].map((speaker_id, channel) => ({
        speaker_id,
        sink_id: speaker_id === 'LFE' ? den.id : hdmi.id,
        channel: speaker_id === 'LFE' ? 0 : channel,
        trim_db: 0,
        delay_ms: 0,
      })),
    };
    open();
    const bad = await row(/den-pi/);
    expect(bad).toHaveTextContent('Not connected Fix');
    expect(bad).toHaveAttribute('data-attention');
    expect(within(bad).getByRole('link', { name: /Fix/ })).toHaveAttribute('href', '#/room');
    expect(
      screen.getByText('One output needs attention: Snapcast · den-pi isn’t connected.'),
    ).toBeInTheDocument();
  });

  it('follows the counters', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    play();
    open();
    await row(/HDMI/);
    now.active = [openSink(hdmi.id, { timeline_error_ms: 14, underruns: 3 })];
    await act(() => vi.advanceTimersByTimeAsync(2_100));
    expect(await row(/HDMI/)).toHaveTextContent('14 ms3Out of sync, 14 ms late');
    expect(tile('Dropouts')).toHaveTextContent('3Times an output ran dry');
  });

  it('opens the technical numbers', async () => {
    play();
    open();
    await row(/HDMI/);
    const button = screen.getByRole('button', { name: /Details of This computer/ });
    expect(button).toHaveAttribute('aria-expanded', 'false');
    await user.click(button);
    expect(button).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByText('48 kHz, 8 channels')).toBeInTheDocument();
    await user.click(button);
    expect(screen.queryByText('48 kHz, 8 channels')).not.toBeInTheDocument();
  });

  it('is a list with the same on a phone', async () => {
    setWidth(375);
    play();
    open();
    const list = await screen.findByRole('list', { name: 'Outputs' });
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(within(list).getByRole('listitem')).toHaveTextContent(
      'This computer · HDMIFL, FR, LFE21 ms · 0.4 ms sync error · 0 dropoutsIn sync',
    );
  });

  it('tells the problems of playback and the setup file', async () => {
    daemon.topics.transport = { ...daemon.topics.transport, last_error: 'the output went away' };
    open();
    expect(await screen.findByRole('list', { name: 'Problems' })).toHaveTextContent(
      'The last problem: the output went away.',
    );
    expect(screen.getByText('The outputs are fine, but something went wrong:')).toBeInTheDocument();
  });

  it('says why it has nothing, and tries again', async () => {
    daemon.on('GET /sinks/active', () => ({ status: 500, body: { error: 'the engine stopped' } }));
    open();
    expect(
      await screen.findByRole('heading', { name: "Can't show the outputs" }),
    ).toBeInTheDocument();
    expect(screen.getByText('the engine stopped.')).toBeInTheDocument();
    mockHealth(daemon);
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await row(/HDMI/)).toBeInTheDocument();
  });

  it('says when nothing was found to play on', async () => {
    room.sinks = [];
    daemon.layout = null;
    daemon.topics.sinks = { default_sink: null, active: [] };
    open();
    expect(await screen.findByRole('heading', { name: 'No outputs' })).toBeInTheDocument();
  });

  it('keeps what it had, and says it is old, while the daemon is away', async () => {
    play();
    const store = open();
    await row(/HDMI/);
    daemon.up = false;
    act(() => {
      daemon.drop();
    });
    await waitFor(() => {
      expect(store.getState().connection.phase).toBe('retrying');
    });
    expect(
      screen.getByText('This is how it was when the daemon last answered.'),
    ).toBeInTheDocument();
    expect(await row(/HDMI/)).toHaveTextContent('Ready');
    expect(screen.getByRole('button', { name: 'Save a diagnostics report' })).toBeDisabled();
  });

  it('saves a report without what is private', async () => {
    const save = vi.spyOn(download, 'downloadJson').mockImplementation(() => undefined);
    play();
    daemon.token = 's3cret';
    daemon.topics.transport.file = '/home/me/Secret song.flac';
    render(
      <DaemonProvider store={daemon.store({ token: 's3cret' })}>
        <Health />
      </DaemonProvider>,
    );
    await row(/HDMI/);
    await user.click(screen.getByRole('button', { name: 'Save a diagnostics report' }));
    await waitFor(() => {
      expect(save).toHaveBeenCalledOnce();
    });
    const [name, report] = save.mock.calls[0] ?? [];
    expect(name).toBe('audio-ninja-diagnostics.json');
    const text = JSON.stringify(report);
    expect(text).toContain('"memory_mb":38.4');
    expect(text).toContain('"timeline_error_ms":0.4');
    for (const secret of ['s3cret', 'Secret song', '/setup.toml'])
      expect(text).not.toContain(secret);
  });
});
