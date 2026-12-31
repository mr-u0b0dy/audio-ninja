import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, expect, it } from 'vitest';

import { DaemonProvider } from '../../api';
import { MockCalibration, MockPlacement, place, result } from '../../test/calibration';
import { MockDaemon, idleRun } from '../../test/mockDaemon';
import { MockRoom, speakers } from '../../test/room';
import { Calibrate } from '../Calibrate';

let daemon: MockDaemon;
let found: MockPlacement;
const user = userEvent.setup();

/** After a calibration of these speakers, on one output. */
beforeEach(async () => {
  window.location.hash = '#/calibrate';
  daemon = new MockDaemon();
  new MockRoom(daemon);
  const runs = new MockCalibration(daemon);
  found = new MockPlacement(daemon);
  const ids = ['FL', 'FR', 'C', 'LFE'];
  daemon.layout = { name: 'mine', speakers: speakers(...ids) };
  daemon.topics.speakers.layout_speakers = ids;
  const store = daemon.store();
  render(
    <DaemonProvider store={store}>
      <Calibrate />
    </DaemonProvider>,
  );
  await waitFor(() => {
    expect(store.getState().layout).toBeDefined();
    expect(store.getState().placement).toBeDefined();
  });
  act(() => {
    runs.finish(ids.map((id) => result(id)));
    found.find({
      output: 'null:8',
      compared: ['FL', 'FR', 'C'],
      places: ['seat'],
      speakers: [place('FL'), place('FR'), place('C'), place('LFE', { problem: SUB })],
    });
  });
});

const SUB = 'a subwoofer\u2019s sound is too low to time';
const button = (name: string | RegExp) => screen.getByRole('button', { name });
const find = (part: Parameters<MockPlacement['find']>[0]) => {
  act(() => {
    found.find(part);
  });
};
const ALL = [
  place('FL', { distance_m: 1.72, azimuth: -37, azimuth_within: 3 }),
  place('FR', { distance_m: 2.4, azimuth: 26, azimuth_within: 3 }),
  place('C', { distance_m: 3.09, problem: 'its direction can\u2019t be told' }),
  place('LFE', { problem: SUB }),
];

it('takes one distance, and only a real one', async () => {
  const speaker = screen.getByRole('combobox', { name: 'Speaker' });
  expect(within(speaker).getAllByRole('option')).toHaveLength(3);
  await user.selectOptions(speaker, 'Front right');
  await user.type(screen.getByRole('textbox', { name: 'Metres' }), 'far');
  await user.click(button('Work out the distances'));
  expect(screen.getByRole('alert')).toHaveTextContent('A distance in metres, such as 2.4.');
  await user.clear(screen.getByRole('textbox', { name: 'Metres' }));
  await user.type(screen.getByRole('textbox', { name: 'Metres' }), '2,4{Enter}');
  expect(found.calls).toEqual([['known', { speaker_id: 'FR', distance_m: 2.4 }]]);
});

it('listens from beside the seat and shows how that goes', async () => {
  await user.click(button('Measure 50 cm to the right of your seat'));
  expect(found.calls).toEqual([['measure', { place: 'right' }]]);
  expect(await screen.findByRole('progressbar')).toBeInTheDocument();
  expect(screen.getByText(/the microphone 50 cm to the right of your seat/)).toBeInTheDocument();
  await user.click(button('Cancel'));
  expect(found.calls.at(-1)?.[0]).toBe('cancel');
  // The corrections are still there.
  expect(await screen.findByRole('heading', { name: 'Corrections' })).toBeInTheDocument();

  find({ places: ['seat', 'right'] });
  expect(button('Measure again 50 cm to the right of your seat')).toBeInTheDocument();
  expect(button('Measure 50 cm in front of your seat')).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: /at your listening seat/ })).not.toBeInTheDocument();
});

it('asks for the seat again when the calibration had several outputs', () => {
  find({ places: [] });
  expect(button('Measure at your listening seat')).toBeInTheDocument();
});

it('can listen again louder', async () => {
  find({
    place: 'front',
    run: {
      ...idleRun(),
      state: 'failed',
      error: 'too noisy below 200 Hz. Is a fan or dishwasher running?',
      louder_db: -6,
      request: { sweep_seconds: 3, level_db: -12, repeats: 3 },
    },
  });
  expect(screen.getByRole('alert')).toHaveTextContent('Too noisy below 200 Hz');
  await user.click(button('Measure 6 dB louder'));
  expect(found.calls).toEqual([['measure', { place: 'front', level_db: -6 }]]);
});

it('moves speakers only when told, and back', async () => {
  expect(screen.queryByRole('button', { name: 'Move the speakers' })).not.toBeInTheDocument();
  find({ speakers: ALL, places: ['seat', 'right', 'front'] });
  const list = screen.getByText('What was found').parentElement as HTMLElement;
  const rows = within(list)
    .getAllByRole('listitem')
    .map((li) => li.textContent);
  expect(rows[0]).toMatch(/^Front left37° left · 1.72 mDirection estimated, ±3°. Now 30° left · /);
  expect(rows[2]).toMatch(/^Centre3.09 mNow .*Its direction can’t be told.$/);
  expect(rows[3]).toBe('SubwooferA subwoofer’s sound is too low to time.');
  expect(within(list).getByRole('checkbox', { name: 'Subwoofer' })).toBeDisabled();

  await user.click(within(list).getByRole('checkbox', { name: 'Front right' }));
  await user.click(screen.getByRole('checkbox', { name: 'Use the directions' }));
  expect(within(list).queryByText(/37° left/)).not.toBeInTheDocument();
  await user.click(button('Move the speakers'));
  expect(found.calls).toEqual([
    ['apply', { speakers: ['FL', 'C'], distances: true, directions: false }],
  ]);
  expect(await screen.findByText('Your layout has the new places.')).toBeInTheDocument();
  await user.click(button('Put them back'));
  expect(found.calls.at(-1)?.[0]).toBe('undo');
  expect(await screen.findByRole('button', { name: 'Move the speakers' })).toBeInTheDocument();
});

it('says when the measurements don\u2019t agree', () => {
  find({ problem: 'the microphone heard the same as at the seat. Was it moved?' });
  expect(screen.getByRole('alert')).toHaveTextContent(
    'No directions yet. The microphone heard the same as at the seat. Was it moved?',
  );
});

it('needs speakers that can be compared', () => {
  find({ compared: [], output: null });
  expect(screen.getByText(/speakers that are wired to this computer/)).toBeInTheDocument();
  find({ compared: ['FL'], output: 'null:8' });
  expect(screen.getByText(/two speakers on one output/)).toBeInTheDocument();
});
