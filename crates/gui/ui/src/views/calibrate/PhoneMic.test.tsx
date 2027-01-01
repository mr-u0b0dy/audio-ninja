/** The phone as the microphone: only in the Android app, whose side `phone` stands for. */
import { act, render, screen, waitFor } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import type { PhoneMicrophone } from '../../phone';
import { MockCalibration, MockPlacement, place, result } from '../../test/calibration';
import { MockDaemon } from '../../test/mockDaemon';
import { MockRoom, speakers } from '../../test/room';
import { Calibrate } from '../Calibrate';
import { PUT_DOWN_MS } from './usePhoneMic';

const ID = 'phone-1a2b3c4d';
const user = userEvent.setup();
let daemon: MockDaemon;
let runs: MockCalibration;
let now: PhoneMicrophone;
const phone = {
  microphone: () => JSON.stringify(now),
  listen: vi.fn(),
  stopListening: vi.fn(),
  openSettings: vi.fn(),
};

beforeEach(() => {
  window.location.hash = '#/calibrate';
  daemon = new MockDaemon();
  new MockRoom(daemon);
  runs = new MockCalibration(daemon);
  daemon.layout = { name: 'mine', speakers: speakers('FL', 'FR') };
  daemon.topics.speakers.layout_speakers = ['FL', 'FR'];
  now = { state: 'off', id: ID, ended: 2, why: 'done' };
  vi.clearAllMocks();
  vi.stubGlobal('AudioNinjaAndroid', phone);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function open() {
  const store = daemon.store();
  const view = render(
    <DaemonProvider store={store}>
      <Calibrate />
    </DaemonProvider>,
  );
  await waitFor(() => {
    const { connection, layout, sinkList, queue, placement } = store.getState();
    expect(connection.phase).toBe('live');
    for (const part of [layout, sinkList, queue, placement]) expect(part).toBeDefined();
  });
  return view;
}
const button = (name: string | RegExp) => screen.getByRole('button', { name });
/** The phone is connected, and then it has been put down. */
async function putDown() {
  now = { ...now, state: 'ready' };
  expect(await screen.findByRole('timer')).toHaveTextContent('Measuring starts in 10 s.');
  const later = Date.now() + PUT_DOWN_MS;
  vi.spyOn(Date, 'now').mockReturnValue(later);
}

it('gives time to put the phone down, and then measures with it', async () => {
  await open();
  expect(screen.getByRole('combobox', { name: 'Listen with' })).toHaveDisplayValue('This phone');
  await user.click(button('Start measuring'));
  expect(phone.listen).toHaveBeenCalledOnce();
  expect(screen.getByText('Getting the microphone ready…')).toBeInTheDocument();
  expect(button('Start measuring')).toBeDisabled();
  await putDown();
  expect(screen.getByText(/^Put the phone at your listening seat/)).toBeInTheDocument();
  expect(runs.started).toEqual([]);
  await waitFor(() => {
    expect(runs.started).toEqual([
      {
        speakers: ['FL', 'FR'],
        input_device: ID,
        sweep_seconds: 3,
        level_db: -12,
        repeats: 3,
      },
    ]);
  });
  expect(await screen.findByText(/the phone at your listening seat, with the app/)).toBeVisible();
  expect(phone.stopListening).not.toHaveBeenCalled();
});

it('can be called off, also by going somewhere else', async () => {
  const { unmount } = await open();
  await user.click(button('Start measuring'));
  now = { ...now, state: 'ready' };
  await screen.findByRole('timer');
  await user.click(button('Cancel'));
  expect(phone.stopListening).toHaveBeenCalledOnce();
  expect(screen.queryByRole('timer')).not.toBeInTheDocument();

  await user.click(button('Start measuring'));
  unmount();
  expect(phone.stopListening).toHaveBeenCalledTimes(2);
  expect(runs.started).toEqual([]);
});

it('says why the phone can’t listen', async () => {
  await open();
  await user.click(button('Start measuring'));
  now = { ...now, why: 'refused', ended: 3 };
  expect(await screen.findByRole('alert')).toHaveTextContent(/Android doesn’t let/);
  await user.click(button('Open Android’s settings'));
  expect(phone.openSettings).toHaveBeenCalledOnce();

  await user.click(button('Start measuring'));
  expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  now = { ...now, why: 'old_daemon', ended: 4 };
  expect(await screen.findByRole('alert')).toHaveTextContent(/newer Audio Ninja/);
});

it('can use the computer’s microphone instead', async () => {
  await open();
  await user.selectOptions(screen.getByRole('combobox'), 'The computer’s usual input');
  await user.click(button('Start measuring'));
  expect(phone.listen).not.toHaveBeenCalled();
  expect(runs.started).toHaveLength(1);
  expect(runs.started[0]).not.toHaveProperty('input_device');
});

it('needs no microphone on the computer', async () => {
  runs.devices = [];
  await open();
  await waitFor(() => {
    expect(daemon.requests).toContain('GET /input/devices');
  });
  expect(screen.queryByText(/No microphone found/)).not.toBeInTheDocument();
  expect(button('Start measuring')).toBeEnabled();
});

/** After a calibration with the phone `id`. */
async function calibratedWith(id: string) {
  const found = new MockPlacement(daemon);
  await open();
  act(() => {
    found.find({
      output: 'null:8',
      compared: ['FL', 'FR'],
      places: ['seat'],
      speakers: [place('FL'), place('FR')],
    });
    runs.finish([result('FL'), result('FR')]);
    daemon.change('calibration', {
      request: {
        speakers: ['FL', 'FR'],
        input_device: id,
        sweep_seconds: 3,
        level_db: -12,
        repeats: 3,
      },
    });
  });
  return found;
}

it('listens from the other places too', async () => {
  const found = await calibratedWith(ID);
  expect(screen.getByText(/Turn the phone the same way each time/)).toBeInTheDocument();
  await user.click(button(/Measure 50 cm to the right/));
  await putDown();
  expect(screen.getByText(/^Put the phone 50 cm to the right of your seat/)).toBeInTheDocument();
  await waitFor(() => {
    expect(found.calls).toEqual([['measure', { place: 'right' }]]);
  });
});

it('leaves that to the phone that began', async () => {
  await calibratedWith('phone-another');
  expect(screen.getByText(/Go on in the app on that phone/)).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: /Measure 50 cm/ })).not.toBeInTheDocument();
});

it('is offered nowhere else', async () => {
  vi.stubGlobal('AudioNinjaAndroid', undefined);
  await open();
  const names = screen.getByRole('combobox', { name: 'On the daemon’s computer' });
  expect(names).not.toHaveTextContent('This phone');
  expect(screen.getByText(/The Android app can listen with your phone/)).toBeInTheDocument();
});
