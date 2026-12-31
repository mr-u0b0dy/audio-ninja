import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import { MockCalibration, result } from '../../test/calibration';
import { MockDaemon } from '../../test/mockDaemon';
import { readPresets } from '../../test/presets';
import { MockRoom, hdmi, speakers } from '../../test/room';
import { Calibrate } from '../Calibrate';

let daemon: MockDaemon;
let room: MockRoom;
let runs: MockCalibration;
const user = userEvent.setup();

beforeEach(() => {
  window.location.hash = '#/calibrate';
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  runs = new MockCalibration(daemon);
  use('FL', 'FR', 'C');
});

/** The layout in use, wired automatically. */
function use(...ids: string[]) {
  daemon.layout = { name: 'mine', speakers: speakers(...ids) };
  daemon.topics.speakers.layout_speakers = ids;
}

async function open() {
  const store = daemon.store();
  const view = render(
    <DaemonProvider store={store}>
      <Calibrate />
    </DaemonProvider>,
  );
  await waitFor(() => {
    const { connection, layout, sinkList, queue } = store.getState();
    expect(connection.phase).toBe('live');
    for (const part of [layout, sinkList, queue]) expect(part).toBeDefined();
  });
  return view;
}
/** Goes straight to the results. */
async function review(...args: Parameters<MockCalibration['finish']>) {
  await open();
  act(() => {
    runs.finish(...args);
  });
}
const button = (name: string | RegExp) => screen.getByRole('button', { name });
const box = (name: string) => screen.getByRole('checkbox', { name });
const step = () =>
  within(screen.getByRole('list', { name: 'Steps' }))
    .getAllByRole('listitem')
    .find((li) => li.getAttribute('aria-current') === 'step')?.textContent;

describe('getting ready', () => {
  it('starts with the usual microphone and every speaker', async () => {
    await open();
    expect(step()).toBe('Step 1 · nowMicrophone');
    const mic = screen.getByRole('combobox', { name: 'On the daemon’s computer' });
    expect(mic).toHaveDisplayValue('The computer’s usual input');
    expect(screen.getByText(/It takes about 46 seconds/)).toBeInTheDocument();
    await user.click(button('Start measuring'));
    expect(runs.started).toEqual([
      { speakers: ['FL', 'FR', 'C'], sweep_seconds: 3, level_db: -12, repeats: 3 },
    ]);
  });

  it('takes another microphone, tone and fewer speakers', async () => {
    await open();
    await screen.findByRole('option', { name: 'UMIK-1' });
    await user.selectOptions(screen.getByRole('combobox'), 'UMIK-1');
    await user.click(box('Front right'));
    expect(screen.getByText(/may not line up with the rest/)).toBeInTheDocument();
    fireEvent.change(screen.getByRole('slider', { name: 'Length' }), { target: { value: '6' } });
    fireEvent.change(screen.getByRole('slider', { name: 'Level' }), { target: { value: '-20' } });
    fireEvent.change(screen.getByRole('slider', { name: 'Repeats' }), { target: { value: '5' } });
    await user.click(button('Start measuring'));
    expect(runs.started).toEqual([
      {
        speakers: ['FL', 'C'],
        input_device: 'UMIK-1',
        sweep_seconds: 6,
        level_db: -20,
        repeats: 5,
      },
    ]);
  });

  it('leaves out speakers that can’t play', async () => {
    daemon.topics.speakers.routing_mode = 'manual';
    daemon.topics.speakers.routes = ['FL', 'FR'].map((speaker_id, channel) => ({
      speaker_id,
      sink_id: hdmi.id,
      channel,
      trim_db: 0,
      delay_ms: 0,
    }));
    await open();
    expect(box('Centre')).toBeDisabled();
    expect(box('Centre')).not.toBeChecked();
    expect(screen.getByText('Not wired')).toBeInTheDocument();
    await user.click(button('Start measuring'));
    expect(runs.started[0]?.speakers).toEqual(['FL', 'FR']);
  });

  it('can’t measure speakers that share a stereo mix', async () => {
    room.sinks = [
      {
        ...hdmi,
        capabilities: { ...hdmi.capabilities, stereo_zone: true, discrete_channels: false },
      },
    ];
    await open();
    expect(
      screen.getByText(/share This computer · HDMI, which plays one stereo mix/),
    ).toBeVisible();
    expect(box('Front left')).toBeDisabled();
    expect(button('Start measuring')).toBeDisabled();
  });

  it('needs a microphone', async () => {
    runs.devices = [
      {
        id: 'system',
        name: 'System Audio Loopback',
        device_type: 'loopback',
        max_channels: 2,
        available: true,
        noise_reduction: null,
      },
    ];
    await open();
    expect(await screen.findByText(/No microphone found/)).toBeInTheDocument();
    expect(button('Start measuring')).toBeDisabled();
    runs.devices = new MockCalibration(new MockDaemon()).devices;
    await user.click(button('Look again'));
    expect(await screen.findByRole('option', { name: 'Webcam' })).toBeInTheDocument();
    expect(button('Start measuring')).toBeEnabled();
  });

  it('waits until nothing plays', async () => {
    daemon.topics.transport.transport_state = 'Playing';
    await open();
    expect(button('Start measuring')).toBeDisabled();
    await user.click(button('Pause'));
    await waitFor(() => {
      expect(button('Start measuring')).toBeEnabled();
    });
  });

  it('says so without speakers, and when they can’t be read', async () => {
    daemon.layout = null;
    const view = await open();
    expect(screen.getByRole('link', { name: 'Choose a layout' })).toHaveAttribute(
      'href',
      '#/room/edit',
    );
    view.unmount();
    daemon.on('GET /layout', () => ({ status: 500, body: { error: 'broken' } }));
    render(
      <DaemonProvider store={daemon.store()}>
        <Calibrate />
      </DaemonProvider>,
    );
    expect(await screen.findByText("Can't show the speakers")).toBeInTheDocument();
  });

  it('shows why the daemon refused', async () => {
    await open();
    daemon.on('POST /calibration/start', () => ({
      status: 409,
      body: { error: 'already running' },
    }));
    await user.click(button('Start measuring'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't start measuring: already running",
    );
  });
});

describe('measuring', () => {
  it('names the speaker, the progress and who had their turn', async () => {
    await open();
    await user.click(button('Start measuring'));
    act(() => {
      runs.step('FR', 0.4);
    });
    expect(step()).toBe('Step 2 · nowMeasure each speaker');
    expect(screen.getByRole('status')).toHaveTextContent('Speaker 2 of 3Front right');
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '40');
    const turns = screen.getByRole('region', { name: 'Recorded so far' });
    expect(
      within(turns)
        .getAllByRole('listitem')
        .map((li) => li.textContent),
    ).toEqual(['Front leftRecorded', 'Front rightTone 1 of 3', 'Centre']);
    act(() => {
      runs.step('FL', 0.8, { step: 'check', sweep: null });
    });
    expect(screen.getByRole('status')).toHaveTextContent('Once moreFront left');
    act(() => {
      daemon.change('calibration', { state: 'analyzing', current_speaker: null });
    });
    expect(screen.getByRole('status')).toHaveTextContent('Working out the corrections');
    expect(button('Cancel')).toBeDisabled();
  });

  it('listens to the room before each speaker, and shows its noise', async () => {
    await open();
    await user.click(button('Start measuring'));
    expect(screen.getByText(/Listening to the room first/)).toBeInTheDocument();
    expect(screen.queryByRole('meter')).not.toBeInTheDocument();
    act(() => {
      runs.step('FL', 0.05, { mic: { level_db: -61.6, noise_db: null } });
    });
    const meter = screen.getByRole('meter', { name: 'Microphone' });
    expect(meter).toHaveAttribute('aria-valuetext', '−62 dBFS');
    act(() => {
      runs.step('FL', 0.1, { step: 'sweep', sweep: 1, mic: { level_db: -30, noise_db: -61.6 } });
    });
    expect(meter).toHaveAttribute('aria-valuenow', '-30');
    expect(meter).toHaveAttribute('aria-valuetext', '−30 dBFS, room noise −62 dBFS');
    expect(screen.getByText('Room noise −62 dBFS')).toBeInTheDocument();
  });

  it('that is too noisy can be tried again louder, with the same settings', async () => {
    await open();
    await screen.findByRole('option', { name: 'UMIK-1' });
    await user.selectOptions(screen.getByRole('combobox'), 'UMIK-1');
    await user.click(box('Centre'));
    await user.click(button('Start measuring'));
    act(() => {
      runs.fail('too noisy below 200 Hz. Is a fan or dishwasher running?', -6);
    });
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Too noisy below 200 Hz. Is a fan or dishwasher running? Nothing was changed.',
    );
    // What was chosen is still there.
    expect(await screen.findByRole('combobox')).toHaveDisplayValue('UMIK-1');
    expect(box('Centre')).not.toBeChecked();
    await user.click(button('Measure 6 dB louder'));
    const [first, second] = runs.started;
    expect(second).toEqual({ ...first, level_db: -6 });
    expect(second?.input_device).toBe('UMIK-1');
  });

  it('keeps the keyboard in the view when its button goes', async () => {
    await open();
    await user.click(button('Start measuring'));
    await screen.findByRole('progressbar');
    expect(document.activeElement).toContainElement(screen.getByRole('progressbar'));
  });

  it('can be stopped, and nothing changes', async () => {
    await open();
    await user.click(button('Start measuring'));
    await user.click(await screen.findByRole('button', { name: 'Cancel' }));
    expect(await screen.findByText('Stopped. Nothing was changed.')).toBeInTheDocument();
    expect(step()).toBe('Step 1 · nowMicrophone');
  });

  it('says what went wrong, by the speaker’s name', async () => {
    await open();
    act(() => {
      runs.fail('speaker FR was not heard');
    });
    expect(screen.getByRole('alert')).toHaveTextContent(
      'The measurement stopped. Front right was not heard. Nothing was changed.',
    );
    expect(button('Start measuring')).toBeEnabled();
    expect(screen.queryByRole('button', { name: /louder/ })).not.toBeInTheDocument();
  });
});

describe('the results', () => {
  const peq = [{ freq_hz: 62, gain_db: -7.5, q: 4.3 }];

  it('have delay, level and EQ, and the response of one speaker', async () => {
    await review([result('FL', { delay_ms: 2.5, trim_db: -3, peq }), result('FR'), result('C')]);
    expect(step()).toBe('Step 3 · nowReview');
    expect(button(/Front left/)).toHaveTextContent('Front left2.5 ms · −3.0 dB · 1 EQ band');
    expect(button(/Front left/)).toHaveAttribute('aria-pressed', 'true');
    expect(
      screen.getByRole('img', { name: /response of Front left.*before and after/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Peaks taken down: 62 Hz by 7.5 dB. The tone stood 55 dB/),
    ).toBeInTheDocument();
    await user.click(button(/Front right/));
    expect(screen.getByRole('img', { name: /response of Front right/ })).toBeInTheDocument();
    expect(screen.getByText(/No peaks to take down/)).toBeInTheDocument();
  });

  it('say when a sudden noise spoiled a tone', async () => {
    await open();
    await user.click(button('Start measuring'));
    act(() => {
      runs.finish([result('FL', { sweeps_used: 2 }), result('FR')]);
    });
    expect(screen.getByText(/2 of its 3 tones were used: a sudden noise/)).toBeInTheDocument();
    await user.click(button(/Front right/));
    expect(screen.queryByText(/sudden noise/)).not.toBeInTheDocument();
  });

  it('come with the warnings', async () => {
    await review([result('FL')], ['speaker FL is barely above the noise; check that it is on']);
    expect(
      screen.getByText('Front left is barely above the noise; check that it is on.'),
    ).toBeInTheDocument();
  });

  it('are applied to the wiring that plays now, not in the layout’s order', async () => {
    // Sides before backs, as in the 7.1 preset; an 8-channel output has the backs first.
    const seven = readPresets().find((p) => p.name === '7.1')?.speakers ?? [];
    use(...seven.map((s) => s.id));
    daemon.layout?.speakers.forEach((s, i) => Object.assign(s, seven[i]));
    await review([result('SL', { delay_ms: 1 })]);
    expect(button('Export for CamillaDSP')).toBeEnabled();
    await user.click(button('Apply'));
    expect(await screen.findByText('The corrections are in use.')).toBeInTheDocument();
    const [, body] = room.sent.find(([route]) => route === 'POST /routing') ?? [];
    const { routes } = body as { routes: { speaker_id: string; channel: number }[] };
    expect(routes.map((r) => [r.speaker_id, r.channel])).toEqual([
      ['FL', 0],
      ['FR', 1],
      ['C', 2],
      ['LFE', 3],
      ['SL', 6],
      ['SR', 7],
      ['RL', 4],
      ['RR', 5],
    ]);
    expect(daemon.requests.slice(-2)).toEqual(['POST /routing', 'POST /calibration/apply']);
    expect(step()).toBeUndefined();
    expect(screen.queryByRole('button', { name: 'Apply' })).not.toBeInTheDocument();
  });

  it('go into a wiring made by hand as it is', async () => {
    daemon.topics.speakers.routing_mode = 'manual';
    await review([result('FL')]);
    await user.click(button('Apply'));
    await screen.findByText('The corrections are in use.');
    expect(daemon.requests).not.toContain('POST /routing');
  });

  it('are exported as a file', async () => {
    const made = vi.fn<(blob: Blob) => string>(() => 'blob:x');
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: made, revokeObjectURL: vi.fn() }));
    const click = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => undefined);
    await review([result('FL'), result('FR'), result('C')]);
    await user.click(button('Export for CamillaDSP'));
    await waitFor(() => {
      expect(click).toHaveBeenCalledOnce();
    });
    expect(await made.mock.calls[0]?.[0].text()).toBe('devices:\n');
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('can’t be used for other speakers', async () => {
    await review([result('SL')]);
    expect(screen.getByText(/The speakers have changed/)).toBeInTheDocument();
    expect(button('Apply')).toBeDisabled();
  });

  it('go aside for another measurement', async () => {
    await review([result('FL')]);
    await user.click(button('Measure again'));
    expect(step()).toBe('Step 1 · nowMicrophone');
    await user.click(button('Start measuring'));
    expect(await screen.findByRole('progressbar')).toBeInTheDocument();
  });
});
