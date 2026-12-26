import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import type { DaemonStore, Schemas } from '../../api';
import { MockDaemon } from '../../test/mockDaemon';
import { MockRoom, speakers } from '../../test/room';
import { setWidth } from '../../test/viewport';
import { Room } from '../Room';
import { downloadJson } from './download';

vi.mock('./download', () => ({ downloadJson: vi.fn() }));

let daemon: MockDaemon;
let room: MockRoom;
const user = userEvent.setup();

beforeEach(() => {
  window.location.hash = '#/room/edit';
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  room.save('Living room', ['FL', 'FR', 'LFE'], '2.1');
  room.save('Desk', ['FL', 'FR']);
  room.use('living-room');
});

async function open(store: DaemonStore = daemon.store()) {
  const view = render(
    <DaemonProvider store={store}>
      <Room />
    </DaemonProvider>,
  );
  await screen.findByRole('textbox', { name: 'Layout name' });
  await screen.findByRole('button', { name: '5.1.4' });
  return { ...view, store };
}

const button = (name: string | RegExp) => screen.getByRole('button', { name });
const field = (name: string) => screen.getByRole('textbox', { name });
const title = () => field('Layout name');
const last = (route: string) => room.sent.filter(([r]) => r === route).at(-1)?.[1];
const state = () => screen.getAllByRole('status').map((s) => s.textContent);

async function type(name: string, text: string) {
  await user.clear(field(name));
  await user.type(field(name), `${text}{Enter}`);
}

describe('the layout in use', () => {
  it('opens, and saving a moved speaker applies it', async () => {
    await open();
    expect(title()).toHaveValue('Living room');
    expect(state()).toContain('In use');
    expect(button('Save layout')).toBeDisabled();

    await user.click(button('Front left, FL'));
    await type('Angle', '-40');
    await type('Distance', '2,4 m');
    expect(field('Angle')).toHaveValue('−40°');
    expect(field('Distance')).toHaveValue('2.40 m');
    expect(state()).toContain('Changes not saved');
    await user.click(button('Save layout'));
    await waitFor(() => {
      expect(state()).toContain('Saved. In use');
    });
    const { speakers: sent = [], ...rest } = last(
      'PUT /layouts/living-room',
    ) as Schemas['LayoutRequest'];
    expect(rest).toEqual({ name: 'Living room', based_on: '2.1' });
    expect(sent[0]).toMatchObject({ id: 'FL', azimuth: -40, distance: 2.4, label: 'M+030' });
    expect(sent[0]).not.toHaveProperty('position');
    expect(button('Save layout')).toBeDisabled();
  });

  it('follows the daemon until something is changed here', async () => {
    await open();
    act(() => {
      room.use('desk');
    });
    await waitFor(() => {
      expect(title()).toHaveValue('Desk');
    });
    await user.type(title(), ' two');
    act(() => {
      room.use('living-room');
    });
    await waitFor(() => {
      expect(state()).toContain('Changes not saved');
    });
    expect(title()).toHaveValue('Desk two');
  });

  it('is saved and put in use again when it wasn’t a saved one', async () => {
    daemon.layout = { name: 'stereo', speakers: speakers('FL', 'FR') };
    daemon.topics.speakers = { ...daemon.topics.speakers, active_layout: null };
    await open();
    expect(state()).toContain('Not saved');
    expect(button(/stereo 2 speakers · in use, not saved/)).toHaveAttribute('aria-current', 'true');
    await user.clear(title());
    await user.type(title(), 'Bedroom');
    await user.click(button('Save layout'));
    await waitFor(() => {
      expect(state()).toContain('Saved. In use');
    });
    expect(room.sent.map(([route]) => route)).toEqual([
      'POST /layouts',
      'POST /layouts/bedroom/activate',
    ]);
  });
});

describe('speakers', () => {
  const drawing = () => screen.getByRole('group', { name: 'Speakers' });
  const mark = (id: string) => {
    const found = drawing().querySelector(`[data-speaker="${id}"]`);
    if (!found) throw new Error(`No mark ${id}`);
    return found;
  };

  it('are dragged to where they stand', async () => {
    await open();
    const box = drawing().getAttribute('viewBox')?.split(' ').map(Number) ?? [];
    const [x = 0, y = 0, width = 0, height = 0] = box;
    // One pixel per unit of the drawing, so its numbers are the page's.
    drawing().getBoundingClientRect = () => new DOMRect(x, y, width, height);
    drawing().setPointerCapture = vi.fn();
    const at = (clientX: number, clientY: number) => ({ clientX, clientY, isPrimary: true });
    fireEvent.pointerDown(mark('FR'), at(85, -147));
    fireEvent.pointerMove(drawing(), at(86, -147));
    expect(state()).toContain('In use');
    fireEvent.pointerMove(drawing(), at(170, 0));
    fireEvent.pointerUp(drawing(), at(170, 0));
    fireEvent.pointerMove(drawing(), at(0, 170));
    expect(field('Name')).toHaveValue('Front right');
    expect(field('Angle')).toHaveValue('90°');
    expect(field('Distance')).toHaveValue('1.00 m');
    expect(state()).toContain('Changes not saved');
    await user.click(button('Discard changes'));
    expect(field('Angle')).toHaveValue('30°');
    expect(state()).toContain('In use');
  });

  it('are added, given a standard place, named and removed', async () => {
    await open();
    await user.click(button('Add speaker'));
    expect(field('Name')).toHaveFocus();
    const position = screen.getByRole('combobox', { name: 'Standard position' });
    expect(within(position).getByRole('option', { name: 'Front left (M+030)' })).toBeDisabled();
    await user.selectOptions(position, 'Top front left (U+030)');
    expect(field('Name')).toHaveValue('Top front left');
    expect(field('Height')).toHaveValue('30°');
    await type('Name', 'Ceiling left');
    await user.click(button('Save layout'));
    await waitFor(() => {
      expect(last('PUT /layouts/living-room')).toBeDefined();
    });
    const { speakers: sent = [] } = last('PUT /layouts/living-room') as Schemas['LayoutRequest'];
    expect(sent.at(-1)).toMatchObject({ id: 'TFL', name: 'Ceiling left', label: 'U+030' });

    await user.click(button('Remove speaker'));
    expect(screen.queryByRole('button', { name: 'Ceiling left' })).not.toBeInTheDocument();
    expect(screen.getByText(/Select a speaker/)).toBeInTheDocument();
  });

  it('keep a number that can’t be, and nothing is saved until it is right', async () => {
    await open();
    await user.click(button('Subwoofer, LFE'));
    await user.clear(field('Distance'));
    await user.type(field('Distance'), 'far');
    await user.click(button('Add speaker'));
    await user.click(button('Subwoofer, LFE'));
    await user.clear(field('Distance'));
    await user.type(field('Distance'), 'far');
    await user.click(button('Save layout'));
    expect(field('Distance')).toHaveAccessibleDescription('0.10 to 100.00 m');
    expect(field('Distance')).toHaveFocus();
    expect(last('PUT /layouts/living-room')).toBeUndefined();
  });
});

describe('layouts', () => {
  it('start from a preset, are saved, then used', async () => {
    await open();
    await user.type(screen.getByRole('searchbox', { name: 'Search presets' }), '4+5');
    expect(screen.queryByRole('button', { name: 'Stereo' })).not.toBeInTheDocument();
    await user.click(button('5.1.4'));
    expect(title()).toHaveValue('5.1.4');
    expect(button('5.1.4')).toHaveAttribute('aria-pressed', 'true');
    expect(state()).toContain('Not saved');
    await user.type(title(), ' cinema');
    await user.click(button('Save layout'));
    expect(last('POST /layouts')).toMatchObject({ name: '5.1.4 cinema', based_on: '5.1.4' });
    await user.click(await screen.findByRole('button', { name: 'Use this layout' }));
    await waitFor(() => {
      expect(state()).toContain('In use now. In use');
    });
    expect(daemon.topics.speakers.active_layout).toBe('5.1.4-cinema');
  });

  it('ask before unsaved changes are lost', async () => {
    await open();
    await user.type(title(), '!');
    await user.click(button(/^Desk/));
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Your changes to Living room! aren’t saved.',
    );
    await user.click(button('Keep editing'));
    expect(title()).toHaveValue('Living room!');
    await user.click(button(/^Desk/));
    await user.click(button('Discard them and open Desk'));
    await waitFor(() => {
      expect(title()).toHaveValue('Desk');
    });
    expect(state()).toContain('Not in use');
  });

  it('keep unsaved changes while another view is open', async () => {
    const { unmount, store } = await open();
    await user.type(title(), '!');
    unmount();
    await open(store);
    expect(title()).toHaveValue('Living room!');
  });

  it('are exported once saved', async () => {
    const file = { format: 'audio-ninja-layout', version: 1 };
    daemon.on('GET /layouts/living-room/export', () => ({ body: file }));
    await open();
    await user.type(title(), '!');
    await user.click(button('Export'));
    expect(screen.getByRole('alert')).toHaveTextContent('Save the layout first');
    await user.click(button('Discard changes'));
    await user.click(button('Export'));
    await waitFor(() => {
      expect(downloadJson).toHaveBeenCalledWith('living-room.layout.json', file);
    });
  });

  it('are imported from a file, or refused', async () => {
    await open();
    const input = screen.getByLabelText('Layout file', { selector: 'input' });
    await user.upload(input, new File(['not json'], 'a.json', { type: 'application/json' }));
    expect(await screen.findByRole('alert')).toHaveTextContent("That isn't a layout file");
    const layout = { name: 'Studio', speakers: speakers('FL', 'FR') };
    const text = JSON.stringify({ format: 'audio-ninja-layout', version: 1, layout });
    await user.upload(input, new File([text], 'b.json', { type: 'application/json' }));
    await waitFor(() => {
      expect(title()).toHaveValue('Studio');
    });
    expect(state()).toContain('Imported and saved. Not in use');
    expect(await screen.findByRole('button', { name: /^Studio/ })).toBeInTheDocument();
  });

  it('are deleted after asking', async () => {
    await open();
    await user.click(button(/^Desk/));
    await waitFor(() => {
      expect(title()).toHaveValue('Desk');
    });
    await user.click(button('Delete layout'));
    await user.click(button('Delete layout'));
    await waitFor(() => {
      expect(title()).toHaveValue('Living room');
    });
    expect(state()).toContain('Desk is deleted. In use');
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: /^Desk/ })).not.toBeInTheDocument();
    });
  });

  it('need a name', async () => {
    await open();
    await user.clear(title());
    await user.click(button('Save layout'));
    expect(screen.getByRole('alert')).toHaveTextContent('Give the layout a name.');
  });

  it('show why the daemon refused, with the changes kept', async () => {
    room.change('PUT /layouts/living-room', () => ({
      status: 409,
      body: { error: 'a calibration is running' },
    }));
    await open();
    await user.type(title(), '!');
    await user.click(button('Save layout'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't save the layout: a calibration is running",
    );
    expect(title()).toHaveValue('Living room!');
  });
});

it('starts with nothing: a preset or a first speaker', async () => {
  daemon.layout = null;
  daemon.topics.speakers = { ...daemon.topics.speakers, active_layout: null };
  await open();
  expect(screen.getByText('Start from a preset, or add a speaker.')).toBeInTheDocument();
  await user.click(button('Add speaker'));
  expect(button('New speaker, S1')).toBeInTheDocument();
});

it('has the plan first where there is no room for three columns', async () => {
  const order = () => [...document.querySelectorAll('.editor > *')].map((e) => e.className);
  await open();
  expect(order()).toEqual(['editor__layouts', 'editor__main', 'editor__speaker']);
  setWidth(390);
  expect(order()).toEqual(['editor__main', 'editor__speaker', 'editor__layouts']);
});

describe('bass', () => {
  const size = () => screen.getByRole('combobox', { name: 'This speaker' });
  const subs = () => within(screen.getByRole('list', { name: 'Subwoofers' }));

  it('of a small speaker goes to the subwoofers, at once and in every layout', async () => {
    await open();
    await user.click(button('Front left, FL'));
    expect(size()).toHaveValue('large');
    expect(screen.queryByRole('textbox', { name: 'Crossover' })).not.toBeInTheDocument();
    await user.selectOptions(size(), 'Small, below 80 Hz goes to the subs');
    await waitFor(() => {
      expect(size()).toHaveValue('small');
    });
    expect(last('POST /bass')).toEqual({ speakers: [{ id: 'FL', size: 'small' }] });
    await type('Crossover', '100');
    expect(last('POST /bass')).toEqual({ speakers: [{ id: 'FL', crossover_hz: 100 }] });
    expect(await screen.findByText('Small, below 100 Hz goes to the subs')).toBeInTheDocument();
    // Nothing of it is part of the layout.
    expect(state()).toContain('In use');

    await user.click(button('Front right, FR'));
    expect(size()).toHaveValue('large');
  });

  it('shows each subwoofer’s level and delay, and sets the LFE gain', async () => {
    const route = { sink_id: 'cpal:HDMI', channel: 3, trim_db: 1.5, delay_ms: 3.24 };
    daemon.topics.speakers = {
      ...daemon.topics.speakers,
      routes: [{ speaker_id: 'LFE', ...route }],
    };
    await open();
    await user.click(button('Subwoofer, LFE'));
    expect(screen.queryByRole('combobox', { name: 'This speaker' })).not.toBeInTheDocument();
    expect(subs().getByRole('listitem')).toHaveTextContent('Subwoofer+1.5 dB · 3.2 ms');
    expect(field('LFE channel')).toHaveValue('10.0 dB');
    await type('LFE channel', '20');
    expect(screen.getByRole('alert')).toHaveTextContent('−20.0 to 15.0 dB');
    await type('LFE channel', '0');
    expect(last('POST /bass')).toEqual({ lfe_gain_db: 0 });
  });

  it('waits until a new speaker is saved', async () => {
    await open();
    await user.click(button('Add speaker'));
    expect(screen.getByText(/Save the layout to set where/)).toBeInTheDocument();
  });

  it('says what the daemon refused', async () => {
    await open();
    daemon.on('POST /bass', () => ({ status: 400, body: { error: 'FL is a subwoofer' } }));
    await user.click(button('Front left, FL'));
    await user.selectOptions(size(), 'small');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Couldn’t change the bass: FL is a subwoofer'.replace('’', "'"),
    );
    expect(size()).toHaveValue('large');
  });

  it('is left out with a daemon that has no bass management', async () => {
    delete daemon.topics.config.bass;
    await open();
    await user.click(button('Front left, FL'));
    expect(screen.queryByRole('heading', { name: 'Bass' })).not.toBeInTheDocument();
  });
});
